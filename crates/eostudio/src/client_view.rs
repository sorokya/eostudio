#![allow(dead_code)] // r7-paint: the client view grows over points 6-8.

//! Live client view shared by Paint and later offset editing.
//!
//! The module knows nothing about Paint documents: callers hand it what to
//! show (graphic kind, id, frame/action/direction and an optional picture
//! override for the frame being painted) and a sample place, and it builds the
//! real map scene with the same renderer as the map editor.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use std::time::{Duration, Instant};

use bevel::{
    Button, Cursor, Handle, KeyEvent, MouseButton, MouseEvent, MouseKind, Panel, ScrollZoom,
    ScrollZoomAction, Ui, Viewport,
};
use eostudio_core::client_tables::{
    ClientConstant, ClientGroup, ClientTables, DIRECTION_KEYS, PlaceId, PoseAction, PoseGender,
    PoseSide, ScreenAction, defaults_03x_shared, defaults_0028_shared,
};
use eostudio_core::gfx_frames::PreviewWeapon;
use eostudio_core::gfx_lib::{self, SheetKind};
use eostudio_core::keys::Key;
use eostudio_core::map_model::map_tile_size;
use eostudio_core::project::Project;
use eostudio_core::schema::{Anchor, DrawPass, GraphicLayerDef};
use eostudio_render::effects::emotes::EMOTE_SHEET;
use eostudio_render::effects::{
    EffectAnchor, EffectLayer, effect_sprites_with_clock, ground_item_sprites,
};
use eostudio_render::effects::{
    HUD_SHEET, HealthBarPose, HealthBarTarget, emote_bubble_rect, health_bar_sprites,
    npc_balloon_position, npc_name_position, player_balloon_position, player_name_position,
    player_text_position, swing_effect_sprites,
};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{MapHooks, MapRenderOptions, MapSceneCache};
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock, Direction,
    DollGraphic, EquipSlot, Equipment, Gender, IRect, Line, NpcAction, Rgba8, Scene, Sprite,
    character_sprites, npc_sprites,
};
use serde::{Deserialize, Serialize};

use crate::bitmap_source::AppBitmapSource;
use crate::iso_stage;
use crate::map_doc;
use crate::outfit::OutfitSettings;

#[derive(Default)]
struct DefaultPlaceCache {
    places: HashMap<(usize, Option<String>), ClientPlace>,
    searches: HashMap<usize, u64>,
}

static DEFAULT_PLACE_CACHE: LazyLock<Mutex<DefaultPlaceCache>> =
    LazyLock::new(|| Mutex::new(DefaultPlaceCache::default()));

#[cfg(test)]
pub(crate) fn default_place_search_count(project: &Project) -> u64 {
    DEFAULT_PLACE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .searches
        .get(&project.instance_id())
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) fn reset_default_place_search_count(project: &Project) {
    DEFAULT_PLACE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .searches
        .insert(project.instance_id(), 0);
}

#[cfg(test)]
pub(crate) fn clear_default_place_cache(project: &Project) {
    let mut cache = DEFAULT_PLACE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let id = project.instance_id();
    cache.places.retain(|(project_id, _), _| *project_id != id);
    cache.searches.remove(&id);
}

/// Whole-percent zoom levels from 100% (one game pixel per screen pixel) up.
pub const ZOOM_LEVELS: [u16; 8] = [100, 200, 300, 400, 600, 800, 1200, 1600];
/// Client View starts at 200%.
pub const ZOOM_DEFAULT: u16 = 200;
/// Smallest zoom level.
pub const ZOOM_MIN: u16 = 100;
/// Largest zoom level.
pub const ZOOM_MAX: u16 = 1600;
/// A full map scene build that takes longer than this many milliseconds marks
/// its map as slow so later loads run on a worker thread.
pub const ASYNC_MAP_LOAD_MS: f64 = 100.0;
/// Very large maps also pre-emptively load their first Client View scene on a
/// worker thread instead of blocking the UI.
pub const ASYNC_MAP_TILE_AREA: i64 = 180 * 180;

/// A remembered sample map place for the client view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientPlace {
    pub map: Key,
    pub x: i32,
    pub y: i32,
}

impl ClientPlace {
    pub fn tile(&self) -> (i32, i32) {
        (self.x, self.y)
    }
}

/// Which actor the Labels view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelActor {
    Npc,
    Player,
}

/// Which actor an effect preview sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectTarget {
    Character,
    Npc,
}

/// What the Client View is showing, independent of Paint's document state.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientSubject {
    /// An NPC sheet frame (`gfx021`).
    Npc {
        graphic: i64,
        direction: Direction,
        action: NpcAction,
        frame: u8,
    },
    /// A worn paperdoll sheet frame; the painted sheet overrides its slot in
    /// the project outfit.
    Paperdoll {
        kind: SheetKind,
        value: u32,
        /// Resource offset of the selected sheet frame (hair colour block etc.).
        offset: u32,
        gender: Gender,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
        /// Weapon category the selected sheet frame needs in the preview.
        weapon: PreviewWeapon,
    },
    /// A character-body sheet frame (`gfx008`) on a fitting character.
    Body {
        skin: u32,
        gender: Gender,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
        /// Weapon category the selected body frame needs in the preview.
        weapon: PreviewWeapon,
    },
    /// A ground item (`gfx023`).
    GroundItem { graphic: i64 },
    /// A spell effect (`gfx024`) on a character or NPC.
    Effect {
        graphic: i64,
        frame: u32,
        direction: Direction,
        target: EffectTarget,
    },
    /// A dressed character posing for one character-pose row.
    Pose {
        pose: PoseAction,
        side: PoseSide,
        gender: PoseGender,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
        /// Whether the Whole Figure row is the picked row.
        whole_figure: bool,
    },
    /// A sample actor with its editable labels.
    Labels {
        actor: LabelActor,
        pose: HealthBarPose,
        focus: Option<PlaceId>,
    },
    /// The gold piles shown side by side on the ground.
    GoldPiles { selected: Option<usize> },
    /// A map graphic library frame placed in its schema layer.
    MapGraphic {
        file: String,
        resource: u32,
        src_rect: Option<IRect>,
    },
    /// A standalone interface or icon picture at 1x on black.
    Picture {
        file: String,
        resource: u32,
        src_rect: Option<IRect>,
    },
}

/// A built Client View scene and camera.
#[derive(Debug, Clone)]
pub struct ClientScene {
    pub scene: Scene,
    pub camera: Camera,
    /// The resolved sample place; `None` is the plain-grass fallback.
    pub place: Option<ClientPlace>,
}

/// Input and lifecycle events from the client view widgets.
#[derive(Debug, Clone)]
pub enum ClientViewEvent {
    Mouse(MouseEvent),
    Key(KeyEvent),
    Resize { width: i32, height: i32 },
    Frame { since: Duration },
}

/// Counters for the cached Client View renderer (tests and perf checks).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClientViewStats {
    /// Full map scene builds (panning, zooming, layer or map-graphic switch).
    pub map_builds: u64,
    /// Full scene builds of any kind (including plain-grass and picture scenes).
    pub scene_builds: u64,
    /// Cheap live updates that reused the cached map scene.
    pub live_updates: u64,
    /// Full map scenes brought in by a background worker thread.
    pub async_loads: u64,
}

/// Sprites replacing a contiguous range in the cached scene (one actor or
/// item drew at the sample tile).
#[derive(Debug, Clone)]
pub struct ClientSpriteReplace {
    pub start: usize,
    pub old_count: usize,
    pub sprites: Vec<Sprite>,
}

/// What changed in the cached Client View for one refresh.
#[derive(Debug, Clone, Default)]
pub struct ClientUpdate {
    /// Replace the whole scene and camera (first render or scene key changed).
    pub full: Option<(Scene, Camera)>,
    /// Replace one sprite range without touching the cached map background.
    pub replace: Option<ClientSpriteReplace>,
    /// Raw bitmaps whose pixels changed; their atlas entries must be re-uploaded.
    pub invalidate: Vec<BitmapRef>,
    /// Replacement scene lines (base grid plus any offset outlines). `None`
    /// keeps the current lines.
    pub lines: Option<Vec<Line>>,
}

/// A full Client View scene built on a worker thread.
#[derive(Debug, Clone)]
pub struct ClientAsyncResult {
    pub(crate) token: u64,
    pub(crate) key: SceneKey,
    pub(crate) scene: Scene,
    pub(crate) camera: Camera,
    pub(crate) place: Option<ClientPlace>,
    pub(crate) anchor: (i32, i32),
    pub(crate) subject_slot: Option<(usize, usize)>,
    pub(crate) built_map: bool,
    pub(crate) invalidate: Vec<BitmapRef>,
}

/// Work handed to a background task to build a slow Client View map scene.
#[derive(Debug)]
pub(crate) struct ClientAsyncJob {
    pub(crate) token: u64,
    pub(crate) key: SceneKey,
    pub(crate) view: ClientView,
    pub(crate) subject: ClientSubject,
    pub(crate) outfit: OutfitSettings,
    pub(crate) painted: Option<BitmapRef>,
}

impl ClientAsyncJob {
    pub(crate) fn build(self, project: Arc<Project>, source: AppBitmapSource) -> ClientAsyncResult {
        let mut map_cache = MapSceneCache::new();
        let built = self.view.build_scene_parts(
            &project,
            &source,
            &self.subject,
            &self.outfit,
            &mut map_cache,
        );
        let mut invalidate = Vec::new();
        if let Some(bitmap) = self.painted {
            invalidate.push(bitmap);
        } else {
            if let Some((start, count)) = built.subject_slot
                && let Some(slice) = built.scene.sprites.get(start..start + count)
            {
                for sprite in slice {
                    if sprite.src.gfx != eostudio_render::CHARACTER_CELL_GFX
                        && !invalidate.contains(&sprite.src)
                    {
                        invalidate.push(sprite.src);
                    }
                }
            }
            if let Some(bitmap) = subject_bitmap(&self.subject)
                && !invalidate.contains(&bitmap)
            {
                invalidate.push(bitmap);
            }
        }
        ClientAsyncResult {
            token: self.token,
            key: self.key,
            scene: built.scene,
            camera: built.camera,
            place: built.place,
            anchor: built.anchor,
            subject_slot: built.subject_slot,
            built_map: built.built_map,
            invalidate,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum SceneSubjectKind {
    Character,
    Npc,
    GroundItem,
    MapGraphic {
        file: String,
        resource: u32,
        src_rect: Option<IRect>,
    },
    Picture {
        file: String,
        resource: u32,
        src_rect: Option<IRect>,
    },
}

impl SceneSubjectKind {
    fn of(subject: &ClientSubject) -> Self {
        match subject {
            ClientSubject::Npc { .. } => Self::Npc,
            ClientSubject::GroundItem { .. } => Self::GroundItem,
            ClientSubject::MapGraphic {
                file,
                resource,
                src_rect,
            } => Self::MapGraphic {
                file: file.clone(),
                resource: *resource,
                src_rect: *src_rect,
            },
            ClientSubject::Picture {
                file,
                resource,
                src_rect,
            } => Self::Picture {
                file: file.clone(),
                resource: *resource,
                src_rect: *src_rect,
            },
            ClientSubject::Paperdoll { .. }
            | ClientSubject::Body { .. }
            | ClientSubject::Effect { .. }
            | ClientSubject::Pose { .. }
            | ClientSubject::Labels { .. }
            | ClientSubject::GoldPiles { .. } => Self::Character,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneKey {
    place: Option<ClientPlace>,
    view_size: (i32, i32),
    camera: Option<(f64, f64)>,
    zoom: u16,
    playing: bool,
    map_frame: u8,
    grid: bool,
    layer: Option<String>,
    subject: SceneSubjectKind,
}

#[derive(Debug)]
struct ClientRenderCache {
    key: Option<SceneKey>,
    scene: Scene,
    camera: Camera,
    place: Option<ClientPlace>,
    anchor: (i32, i32),
    subject_slot: Option<(usize, usize)>,
    map_cache: MapSceneCache,
    map_key: Option<Key>,
    initialized: bool,
    map_builds: u64,
    scene_builds: u64,
    live_updates: u64,
    last_map_build_ms: f64,
    slow_maps: BTreeSet<Key>,
    pending_token: Option<u64>,
    pending_key: Option<SceneKey>,
    next_async_token: u64,
    async_loads: u64,
}

impl Default for ClientRenderCache {
    fn default() -> Self {
        Self {
            key: None,
            scene: Scene::new(),
            camera: Camera::identity(),
            place: None,
            anchor: (0, 0),
            subject_slot: None,
            map_cache: MapSceneCache::default(),
            map_key: None,
            initialized: false,
            map_builds: 0,
            scene_builds: 0,
            live_updates: 0,
            last_map_build_ms: 0.0,
            slow_maps: BTreeSet::new(),
            pending_token: None,
            pending_key: None,
            next_async_token: 0,
            async_loads: 0,
        }
    }
}

struct BuiltClientScene {
    scene: Scene,
    camera: Camera,
    place: Option<ClientPlace>,
    anchor: (i32, i32),
    subject_slot: Option<(usize, usize)>,
    built_map: bool,
}

/// Where a right/middle-button pan started.
#[derive(Debug, Clone, Copy)]
struct ClientDrag {
    start: (i32, i32),
    camera: (f64, f64),
    zoom: u16,
}

/// One editable field pair (x or y may be absent for a one-axis handle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetFieldPair {
    pub x_field: Option<String>,
    pub y_field: Option<String>,
    pub x_sign: i32,
    pub y_sign: i32,
}

/// One editable place in the Client View.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetHit {
    pub group: ClientGroup,
    pub key: String,
    pub label: String,
    pub rect: (i32, i32, i32, i32),
    /// The primary pair's current stored value and client default.
    pub value: (i32, i32),
    pub default_value: (i32, i32),
    pub x_sign: i32,
    pub y_sign: i32,
    /// One pair per affected field; usually one, or all frames with Shift.
    pub fields: Vec<OffsetFieldPair>,
}

/// One drag step or lifecycle event from direct offset editing.
#[derive(Debug, Clone)]
#[allow(clippy::enum_variant_names)]
pub enum ClientEditOutcome {
    DragStart(OffsetHit),
    DragMove {
        hit: OffsetHit,
        /// Pointer movement in whole game pixels since the drag began.
        screen_delta: (i32, i32),
    },
    DragEnd {
        hit: OffsetHit,
        committed: bool,
    },
    DragCancel(OffsetHit),
}

struct EditContext<'a> {
    source: &'a AppBitmapSource,
    subject: &'a ClientSubject,
    outfit: &'a OutfitSettings,
}

#[derive(Debug, Clone, Default)]
struct ClientOffsetEdit {
    hovered: Option<OffsetHit>,
    drag: Option<OffsetDragState>,
    pinned: Option<OffsetHit>,
}

#[derive(Debug, Clone)]
struct OffsetDragState {
    start_hit: OffsetHit,
    hit: OffsetHit,
    start: (i32, i32),
    active: bool,
}

/// A thin 1 px rectangle outline in view-space coordinates.
pub fn outline_lines(rect: (i32, i32, i32, i32), color: [u8; 3], alpha: u8) -> Vec<Line> {
    let (x, y, w, h) = rect;
    let x1 = x.saturating_add(w);
    let y1 = y.saturating_add(h);
    vec![
        Line::new((x, y), (x1, y), color, alpha),
        Line::new((x1, y), (x1, y1), color, alpha),
        Line::new((x1, y1), (x, y1), color, alpha),
        Line::new((x, y1), (x, y), color, alpha),
    ]
}

/// What one pointer event did in the Client View.
#[derive(Debug, Clone, Default)]
pub struct ClientMouseOutcome {
    pub changed: bool,
    pub place_changed: Option<ClientPlace>,
    pub zoom_changed: bool,
    pub edit: Option<ClientEditOutcome>,
}

/// The client view's interactive state, independent of Paint.
#[derive(Debug)]
pub struct ClientView {
    pub zoom: u16,
    pub camera: Option<(f64, f64)>,
    pub view_size: (i32, i32),
    pub grid: bool,
    pub playing: bool,
    pub direction: Direction,
    /// Explicit facing chosen with the toolbar direction buttons; `None`
    /// follows the direction of the frame being painted.
    pub direction_override: Option<Direction>,
    pub place: Option<ClientPlace>,
    pub layer: Option<String>,
    /// Schema graphic layer key of the current map-graphic subject, when the
    /// Client View is showing one. Used only to pick a fitting sample place.
    pub subject_layer: Option<String>,
    pub gesture: ScrollZoom,
    pub clock: Clock,
    pub random_seed: u64,
    /// Test hook: force the background map-load path even for small maps.
    pub(crate) force_async_map_load: bool,
    /// Offset editing drag state (hover outline and active drag).
    edit: ClientOffsetEdit,
    drag: Option<ClientDrag>,
    cache: Mutex<ClientRenderCache>,
}

impl Default for ClientView {
    fn default() -> Self {
        Self {
            zoom: ZOOM_DEFAULT,
            camera: None,
            view_size: (320, 300),
            grid: false,
            playing: false,
            direction: Direction::Down,
            direction_override: None,
            place: None,
            layer: None,
            subject_layer: None,
            // Touchpad two-finger scroll pans; Ctrl+scroll, wheel and pinch zoom.
            gesture: ScrollZoom::new(),
            clock: Clock::default(),
            random_seed: 1,
            force_async_map_load: false,
            edit: ClientOffsetEdit::default(),
            drag: None,
            cache: Mutex::new(ClientRenderCache::default()),
        }
    }
}

impl ClientView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next zoom level above the current one.
    pub fn zoom_in_level(&self) -> u16 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|level| *level > self.zoom)
            .unwrap_or(ZOOM_MAX)
    }

    /// Next zoom level below the current one.
    pub fn zoom_out_level(&self) -> u16 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .rev()
            .find(|level| *level < self.zoom)
            .unwrap_or(ZOOM_MIN)
    }

    /// Current zoom as displayed (`200%`).
    pub fn zoom_percent(&self) -> u16 {
        self.zoom
    }

    /// Snapshot of the cached renderer's build counters.
    pub fn stats(&self) -> ClientViewStats {
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ClientViewStats {
            map_builds: cache.map_builds,
            scene_builds: cache.scene_builds,
            live_updates: cache.live_updates,
            async_loads: cache.async_loads,
        }
    }

    fn snapshot_for_worker(&self) -> ClientView {
        ClientView {
            zoom: self.zoom,
            camera: self.camera,
            view_size: self.view_size,
            grid: self.grid,
            playing: self.playing,
            direction: self.direction,
            direction_override: self.direction_override,
            place: self.place.clone(),
            layer: self.layer.clone(),
            subject_layer: self.subject_layer.clone(),
            gesture: self.gesture.clone(),
            clock: self.clock,
            random_seed: self.random_seed,
            force_async_map_load: false,
            edit: ClientOffsetEdit::default(),
            drag: None,
            cache: Mutex::new(ClientRenderCache::default()),
        }
    }

    /// Starts an asynchronous full map load when the map is large or was slow
    /// before, returning the job for a background task. Returns `None` when
    /// the scene is already current or the map can build synchronously.
    pub(crate) fn start_async_map_load(
        &self,
        project: &Project,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        painted: Option<BitmapRef>,
    ) -> Option<ClientAsyncJob> {
        let place = self.resolved_place(project);
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let key = SceneKey {
            place: place.clone(),
            view_size: self.view_size,
            camera: self.camera,
            zoom,
            playing: self.playing,
            map_frame: if self.playing {
                self.clock.map_tile_frame()
            } else {
                0
            },
            grid: self.grid,
            layer: self.layer.clone(),
            subject: SceneSubjectKind::of(subject),
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache.key.as_ref() == Some(&key) || cache.pending_key.as_ref() == Some(&key) {
            return None;
        }
        let area = place.as_ref().and_then(|place| {
            let map = project.map_documents.get(&place.map)?;
            let schema = project.map_schema()?;
            let (width, height) = map_tile_size(map, schema);
            Some(i64::from(width.max(0)) * i64::from(height.max(0)))
        });
        let slow = place
            .as_ref()
            .is_some_and(|place| cache.slow_maps.contains(&place.map));
        let heavy = self.force_async_map_load
            || slow
            || area.is_some_and(|area| area >= ASYNC_MAP_TILE_AREA)
            || cache.last_map_build_ms > ASYNC_MAP_LOAD_MS;
        if !heavy {
            return None;
        }
        cache.next_async_token = cache.next_async_token.wrapping_add(1);
        let token = cache.next_async_token;
        cache.pending_token = Some(token);
        cache.pending_key = Some(key.clone());
        Some(ClientAsyncJob {
            token,
            key,
            view: self.snapshot_for_worker(),
            subject: subject.clone(),
            outfit: outfit.clone(),
            painted,
        })
    }

    /// Installs a scene produced by a background map load, ignoring stale
    /// results whose token was superseded.
    pub(crate) fn finish_async_map_load(&self, result: ClientAsyncResult) -> Option<ClientUpdate> {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache.pending_token != Some(result.token) {
            return None;
        }
        cache.pending_token = None;
        cache.pending_key = None;
        cache.key = Some(result.key);
        cache.scene = result.scene.clone();
        cache.camera = result.camera;
        cache.place = result.place.clone();
        cache.anchor = result.anchor;
        cache.subject_slot = result.subject_slot;
        cache.map_cache.invalidate();
        cache.map_key = result.place.as_ref().map(|place| place.map.clone());
        cache.initialized = true;
        cache.scene_builds += 1;
        if result.built_map {
            cache.map_builds += 1;
            cache.async_loads += 1;
        }
        cache.live_updates += 1;
        Some(ClientUpdate {
            full: Some((result.scene, result.camera)),
            replace: None,
            invalidate: result.invalidate,
            lines: None,
        })
    }

    /// The remembered place when its map still exists (clamped to that map),
    /// otherwise a sensible default tile on the first real map. `None` only
    /// when the project has no maps to sample.
    pub fn resolved_place(&self, project: &Project) -> Option<ClientPlace> {
        let schema = project.map_schema()?;
        if let Some(place) = &self.place
            && let Some(map) = project.map_documents.get(&place.map)
        {
            let (width, height) = map_tile_size(map, schema);
            if width > 0 && height > 0 {
                return Some(ClientPlace {
                    map: place.map.clone(),
                    x: place.x.clamp(0, width - 1),
                    y: place.y.clamp(0, height - 1),
                });
            }
        }
        default_place_for(project, self.subject_layer.as_deref())
    }

    /// Facing direction for a subject whose frame has `base` direction.
    pub fn effective_direction(&self, base: Direction) -> Direction {
        self.direction_override.unwrap_or(base)
    }

    /// Current view-space top-left camera, resolving the centred default when
    /// the user has not panned.
    pub fn resolved_camera(&self, project: &Project) -> Option<(f64, f64)> {
        let place = self.resolved_place(project)?;
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        Some(
            self.camera
                .unwrap_or_else(|| map_doc::camera_for_center(self.view_size, place.tile(), zoom)),
        )
    }

    fn zoom_around(&mut self, project: &Project, new_zoom: u16, anchor: (f64, f64)) -> bool {
        let new_zoom = new_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if new_zoom == self.zoom {
            return false;
        }
        let Some(place) = self.resolved_place(project) else {
            self.zoom = new_zoom;
            return true;
        };
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let old_camera = self
            .camera
            .unwrap_or_else(|| map_doc::camera_for_center(self.view_size, place.tile(), zoom));
        self.camera = Some(map_doc::zoom_camera_around(
            old_camera, zoom, new_zoom, anchor,
        ));
        self.zoom = new_zoom;
        true
    }

    /// Zooms in one whole level around `anchor` (logical viewport pixels), or
    /// around the viewport centre.
    pub fn zoom_in(&mut self, project: &Project, anchor: Option<(f64, f64)>) -> bool {
        let target = self.zoom_in_level();
        let anchor = anchor.unwrap_or((
            f64::from(self.view_size.0.max(1)) / 2.0,
            f64::from(self.view_size.1.max(1)) / 2.0,
        ));
        self.zoom_around(project, target, anchor)
    }

    /// Zooms out one whole level around `anchor`, or the viewport centre.
    pub fn zoom_out(&mut self, project: &Project, anchor: Option<(f64, f64)>) -> bool {
        let target = self.zoom_out_level();
        let anchor = anchor.unwrap_or((
            f64::from(self.view_size.0.max(1)) / 2.0,
            f64::from(self.view_size.1.max(1)) / 2.0,
        ));
        self.zoom_around(project, target, anchor)
    }

    /// Resets to 100% (1:1) centred on the sample tile.
    pub fn reset_zoom(&mut self, _project: &Project) -> bool {
        let changed = self.zoom != ZOOM_MIN || self.camera.is_some();
        self.zoom = ZOOM_MIN;
        self.camera = None;
        changed
    }

    /// Fits the painted subject and its sample tile into the pane at the
    /// largest whole zoom level (100% or more) that fits.
    pub fn fit(
        &mut self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
    ) -> bool {
        if matches!(subject, ClientSubject::Picture { .. }) {
            return false;
        }
        let Some(place) = self.resolved_place(project) else {
            return false;
        };
        let anchor = eostudio_render::map::tile_to_view((0, 0), place.tile());
        let mut bounds = crate::editor::preview::SpriteBounds {
            min_x: f64::from(anchor.0),
            min_y: f64::from(anchor.1),
            max_x: f64::from(anchor.0 + 64),
            max_y: f64::from(anchor.1 + 32),
        };
        let mut sprites = subject_sprites_at(project, source, outfit, subject, anchor, self.clock);
        if sprites.is_empty()
            && let ClientSubject::MapGraphic {
                file,
                resource,
                src_rect,
            } = subject
            && let Some((_, layer)) = resolved_layer(project, file, self.layer.as_deref())
        {
            let mut scene = Scene::new();
            for (dx, dy) in map_graphic_cells(layer, place.tile()) {
                let origin = (
                    anchor.0 + 32 * (dx - place.x) - 32 * (dy - place.y),
                    anchor.1 + 16 * (dx - place.x) + 16 * (dy - place.y),
                );
                push_map_graphic_sprite(
                    source, file, *resource, *src_rect, layer, origin, &mut scene,
                );
            }
            sprites = scene.sprites;
        }
        if let Some(subject_bounds) = crate::editor::preview::sprite_bounds(&sprites, source) {
            bounds.min_x = bounds.min_x.min(subject_bounds.min_x);
            bounds.min_y = bounds.min_y.min(subject_bounds.min_y);
            bounds.max_x = bounds.max_x.max(subject_bounds.max_x);
            bounds.max_y = bounds.max_y.max(subject_bounds.max_y);
        }
        let view_w = f64::from(self.view_size.0.max(1) - 16);
        let view_h = f64::from(self.view_size.1.max(1) - 16);
        let width = (bounds.max_x - bounds.min_x).max(1.0);
        let height = (bounds.max_y - bounds.min_y).max(1.0);
        let target = ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|level| {
                width * f64::from(*level) / 100.0 <= view_w
                    && height * f64::from(*level) / 100.0 <= view_h
            })
            .unwrap_or(ZOOM_MIN);
        let factor = f64::from(target) / 100.0;
        let centre_x = (bounds.min_x + bounds.max_x) / 2.0;
        let centre_y = (bounds.min_y + bounds.max_y) / 2.0;
        let camera = (
            centre_x - f64::from(self.view_size.0.max(1)) / (2.0 * factor),
            centre_y - f64::from(self.view_size.1.max(1)) / (2.0 * factor),
        );
        let changed = self.zoom != target || self.camera != Some(camera);
        self.zoom = target;
        self.camera = Some(camera);
        changed
    }

    /// Moves the sample to a deterministic-seeded random valid map tile that
    /// differs from the current place whenever the project has another tile.
    pub fn random_next_place(&mut self, project: &Project) -> Option<ClientPlace> {
        self.random_seed = self
            .random_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        let current = self.resolved_place(project);
        let place = crate::sample_place::random_place_for(
            project,
            current.as_ref(),
            self.random_seed,
            self.subject_layer.as_deref(),
        )?;
        self.place = Some(place.clone());
        self.camera = None;
        Some(place)
    }

    /// Cycles to the next schema layer for a shared map graphics library.
    /// Returns `(key, label)` for the newly selected layer.
    pub fn cycle_layer(&mut self, project: &Project, file: &str) -> Option<(String, String)> {
        let choices = layers_for_file(project, file);
        if choices.len() < 2 {
            return None;
        }
        let current_key = resolved_layer(project, file, self.layer.as_deref())
            .map(|(_, layer)| layer.key.clone());
        let index = choices
            .iter()
            .position(|(_, layer)| Some(&layer.key) == current_key.as_ref())
            .unwrap_or(0);
        let (_, next) = choices[(index + 1) % choices.len()];
        self.layer = Some(next.key.clone());
        Some((next.key.clone(), next.label.clone()))
    }

    /// Handles one pointer event on the Client View viewport without offset
    /// editing (used by tests and simple callers).
    pub fn handle_mouse(&mut self, project: &Project, event: &MouseEvent) -> ClientMouseOutcome {
        self.handle_mouse_impl(project, event, None)
    }

    /// Handles one pointer event with optional direct offset editing.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_mouse_with(
        &mut self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        editing: bool,
        event: &MouseEvent,
    ) -> ClientMouseOutcome {
        let ctx = editing.then_some(EditContext {
            source,
            subject,
            outfit,
        });
        self.handle_mouse_impl(project, event, ctx)
    }

    fn handle_mouse_impl(
        &mut self,
        project: &Project,
        event: &MouseEvent,
        edit: Option<EditContext<'_>>,
    ) -> ClientMouseOutcome {
        let mut outcome = ClientMouseOutcome::default();
        let point = (event.position.x, event.position.y);
        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                let hit = edit.and_then(|ctx| {
                    self.offset_hit(
                        project,
                        ctx.source,
                        ctx.subject,
                        ctx.outfit,
                        point,
                        event.modifiers.shift,
                    )
                });
                if let Some(hit) = hit {
                    let start_hit = hit.clone();
                    self.edit.hovered = Some(hit.clone());
                    self.edit.drag = Some(OffsetDragState {
                        start_hit: hit.clone(),
                        hit,
                        start: point,
                        active: false,
                    });
                    self.drag = None;
                    outcome.edit = Some(ClientEditOutcome::DragStart(start_hit));
                    outcome.changed = true;
                } else if let Some(place) = self.place_at_point(project, point) {
                    self.place = Some(place.clone());
                    outcome.changed = true;
                    outcome.place_changed = Some(place);
                }
            }
            MouseKind::Down(MouseButton::Middle) | MouseKind::Down(MouseButton::Right) => {
                if let Some(camera) = self.resolved_camera(project) {
                    self.drag = Some(ClientDrag {
                        start: point,
                        camera,
                        zoom: self.zoom.clamp(ZOOM_MIN, ZOOM_MAX),
                    });
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                if let Some(drag) = self.edit.drag.take() {
                    let committed = drag.active;
                    let hit = drag.hit.clone();
                    self.drag = None;
                    outcome.edit = Some(ClientEditOutcome::DragEnd { hit, committed });
                    outcome.changed = true;
                } else {
                    self.drag = None;
                }
            }
            MouseKind::Up(_) => {
                self.drag = None;
            }
            MouseKind::Move => {
                if let Some(drag) = self.edit.drag.as_mut() {
                    let zoom = f64::from(self.zoom.clamp(ZOOM_MIN, ZOOM_MAX));
                    let dx = f64::from(point.0.saturating_sub(drag.start.0)) * 100.0 / zoom;
                    let dy = f64::from(point.1.saturating_sub(drag.start.1)) * 100.0 / zoom;
                    let screen_delta = (dx.round() as i32, dy.round() as i32);
                    if screen_delta != (0, 0) {
                        drag.active = true;
                    }
                    let start_hit = &drag.start_hit;
                    let mut hit = start_hit.clone();
                    hit.value = (
                        start_hit
                            .value
                            .0
                            .saturating_add(screen_delta.0.saturating_mul(start_hit.x_sign)),
                        start_hit
                            .value
                            .1
                            .saturating_add(screen_delta.1.saturating_mul(start_hit.y_sign)),
                    );
                    hit.rect = (
                        start_hit.rect.0.saturating_add(screen_delta.0),
                        start_hit.rect.1.saturating_add(screen_delta.1),
                        start_hit.rect.2,
                        start_hit.rect.3,
                    );
                    drag.hit = hit.clone();
                    if drag.active {
                        outcome.edit = Some(ClientEditOutcome::DragMove { hit, screen_delta });
                        outcome.changed = true;
                    }
                } else if let Some(pan) = self.drag
                    && (event.buttons.middle || event.buttons.right)
                {
                    let dx = point.0.saturating_sub(pan.start.0);
                    let dy = point.1.saturating_sub(pan.start.1);
                    let camera = map_doc::pan_camera_for_drag(pan.camera, pan.zoom, dx, dy);
                    if Some(camera) != self.resolved_camera(project) {
                        self.camera = Some(camera);
                        outcome.changed = true;
                    }
                } else if let Some(ctx) = edit {
                    let hit =
                        self.offset_hit(project, ctx.source, ctx.subject, ctx.outfit, point, false);
                    if hit != self.edit.hovered {
                        self.edit.hovered = hit;
                        outcome.changed = true;
                    }
                }
            }
            MouseKind::Leave => {
                if self.edit.drag.is_none() && self.edit.hovered.take().is_some() {
                    outcome.changed = true;
                }
            }
            MouseKind::Wheel(delta) if delta != 0 => {
                let steps = (delta.abs() / 3).max(1);
                let direction = delta.signum();
                let anchor = (f64::from(point.0), f64::from(point.1));
                for _ in 0..steps {
                    let changed = if direction > 0 {
                        self.zoom_in(project, Some(anchor))
                    } else {
                        self.zoom_out(project, Some(anchor))
                    };
                    if changed {
                        outcome.changed = true;
                        outcome.zoom_changed = true;
                    }
                }
            }
            MouseKind::HorizontalWheel(delta) if delta != 0 => {
                let steps = (delta.abs() / 3).max(1);
                let direction = delta.signum();
                let anchor = (f64::from(point.0), f64::from(point.1));
                for _ in 0..steps {
                    let changed = if direction > 0 {
                        self.zoom_in(project, Some(anchor))
                    } else {
                        self.zoom_out(project, Some(anchor))
                    };
                    if changed {
                        outcome.changed = true;
                        outcome.zoom_changed = true;
                    }
                }
            }
            MouseKind::WheelPixels { .. } | MouseKind::Zoom { .. } => {
                let action = self.gesture.handle(event.kind, event.modifiers);
                match action {
                    ScrollZoomAction::Zoom { steps } => {
                        let anchor = (f64::from(point.0), f64::from(point.1));
                        for _ in 0..steps.abs() {
                            let changed = if steps > 0 {
                                self.zoom_in(project, Some(anchor))
                            } else {
                                self.zoom_out(project, Some(anchor))
                            };
                            if changed {
                                outcome.changed = true;
                                outcome.zoom_changed = true;
                            }
                        }
                    }
                    ScrollZoomAction::Pan { x, y } => {
                        if let Some(camera) = self.resolved_camera(project) {
                            let next = map_doc::scroll_camera(
                                camera,
                                self.zoom.clamp(ZOOM_MIN, ZOOM_MAX),
                                x.round() as i32,
                                -(y.round() as i32),
                            );
                            if next != camera {
                                self.camera = Some(next);
                                outcome.changed = true;
                            }
                        }
                    }
                    ScrollZoomAction::None => {}
                    _ => {}
                }
            }
            _ => {}
        }
        outcome
    }

    /// Handles Esc while dragging an offset: cancels the drag and returns the
    /// outcome for the app to revert the temporary edit.
    pub fn cancel_edit_key(&mut self, event: &KeyEvent) -> Option<ClientEditOutcome> {
        if !event.pressed || event.key != bevel::Key::Escape {
            return None;
        }
        let drag = self.edit.drag.take()?;
        Some(ClientEditOutcome::DragCancel(drag.hit))
    }

    /// Clears hover and drag editing state (turning Edit Offsets off).
    pub fn clear_offset_edit_state(&mut self) {
        self.edit.hovered = None;
        self.edit.drag = None;
    }

    /// Outlines one layer whose numbers are being edited, without hovering it.
    pub fn set_pinned_offset(&mut self, hit: Option<OffsetHit>) {
        self.edit.pinned = hit;
    }

    /// Whether an offset drag is active.
    pub fn edit_drag_active(&self) -> bool {
        self.edit.drag.is_some()
    }

    /// The pointer shape for offset editing.
    pub fn edit_cursor(&self) -> Cursor {
        if self.edit.drag.is_some() {
            Cursor::Grabbing
        } else if self.edit.hovered.is_some() {
            Cursor::Grab
        } else {
            Cursor::Arrow
        }
    }

    /// The currently hovered offset handle.
    pub fn hovered_offset(&self) -> Option<&OffsetHit> {
        if self.edit.drag.is_some() {
            self.edit.drag.as_ref().map(|drag| &drag.hit)
        } else {
            self.edit.hovered.as_ref()
        }
    }

    /// Recomputes the hovered handle after tables changed (spinner edits).
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_offset_hover(
        &mut self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        point: Option<(i32, i32)>,
    ) {
        if self.edit.drag.is_some() {
            return;
        }
        self.edit.hovered =
            point.and_then(|point| self.offset_hit(project, source, subject, outfit, point, false));
    }

    /// Builds the outline handle for a named pose layer (field prefix).
    pub fn pose_layer_hit_by_prefix(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        prefix: &str,
    ) -> Option<OffsetHit> {
        let anchor = self.subject_anchor(project);
        let tables = source.client_tables();
        let defaults = default_client_tables(&tables.preset);
        let entries =
            pose_layer_entries(project, source, outfit, subject, &tables, &defaults, anchor)?;
        entries
            .into_iter()
            .find(|entry| entry.layer.field().0 == prefix)
            .map(|entry| entry.hit)
    }

    /// Builds the outline handle for the Whole Figure screen position.
    pub fn pose_whole_figure_hit(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
    ) -> Option<OffsetHit> {
        let anchor = self.subject_anchor(project);
        let tables = source.client_tables();
        let defaults = default_client_tables(&tables.preset);
        whole_figure_hit(project, source, outfit, subject, &tables, &defaults, anchor)
    }

    /// Finds the editable offset handle at a viewport point.
    #[allow(clippy::too_many_arguments)]
    pub fn offset_hit(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        point: (i32, i32),
        all_frames: bool,
    ) -> Option<OffsetHit> {
        let (world_x, world_y) = self.point_to_world(project, point);
        let probe = (world_x.floor() as i32, world_y.floor() as i32);
        let anchor = self.subject_anchor(project);
        let tables = source.client_tables();
        let defaults = default_client_tables(&tables.preset);
        let in_rect = |rect: (i32, i32, i32, i32)| -> bool {
            probe.0 >= rect.0
                && probe.0 < rect.0.saturating_add(rect.2)
                && probe.1 >= rect.1
                && probe.1 < rect.1.saturating_add(rect.3)
        };
        match subject {
            ClientSubject::Npc {
                graphic,
                direction,
                action,
                frame,
            } => {
                let row = tables.npc(*graphic)?;
                let default_row = defaults.npc(*graphic)?;
                let name = first_record_name_for_graphic(project, "npcs", "gfx021", *graphic)
                    .unwrap_or_else(|| "NPC".to_owned());
                let tag = npc_name_position(&tables, anchor, row.name_height, 54, 12);
                let tag_rect = (tag.0, tag.1, 54, 12);
                if in_rect(tag_rect) {
                    return Some(OffsetHit {
                        group: ClientGroup::Npc,
                        key: graphic.to_string(),
                        label: format!("{name} Name Tag"),
                        rect: tag_rect,
                        value: (0, row.name_height),
                        default_value: (0, default_row.name_height),
                        x_sign: 0,
                        y_sign: -1,
                        fields: vec![OffsetFieldPair {
                            x_field: None,
                            y_field: Some("name_height".to_owned()),
                            x_sign: 0,
                            y_sign: -1,
                        }],
                    });
                }
                let sprites =
                    npc_sprites(*graphic, *direction, *action, *frame, anchor, None, source);
                let bounds = crate::editor::preview::sprite_bounds(&sprites, source)?;
                let rect = bounds_rect(&bounds);
                if !in_rect(rect) {
                    return None;
                }
                let attack = *action == NpcAction::Attack && *frame == 1;
                let x_sign = if direction.is_mirrored() { -1 } else { 1 };
                if attack {
                    let y_sign = if direction.is_front_side() { 1 } else { -1 };
                    Some(OffsetHit {
                        group: ClientGroup::Npc,
                        key: graphic.to_string(),
                        label: name,
                        rect,
                        value: (row.attack_x, row.attack_y),
                        default_value: (default_row.attack_x, default_row.attack_y),
                        x_sign,
                        y_sign,
                        fields: vec![OffsetFieldPair {
                            x_field: Some("attack_x".to_owned()),
                            y_field: Some("attack_y".to_owned()),
                            x_sign,
                            y_sign,
                        }],
                    })
                } else {
                    Some(OffsetHit {
                        group: ClientGroup::Npc,
                        key: graphic.to_string(),
                        label: name,
                        rect,
                        value: (row.x, row.y),
                        default_value: (default_row.x, default_row.y),
                        x_sign,
                        y_sign: 1,
                        fields: vec![OffsetFieldPair {
                            x_field: Some("x".to_owned()),
                            y_field: Some("y".to_owned()),
                            x_sign,
                            y_sign: 1,
                        }],
                    })
                }
            }
            ClientSubject::Effect {
                graphic,
                frame,
                target,
                ..
            } => {
                let effect_id = u8::try_from(graphic.saturating_sub(1)).ok()?;
                let row = tables.effect(effect_id)?;
                let default_row = defaults.effect(effect_id)?;
                let effect_anchor = match target {
                    EffectTarget::Character => EffectAnchor::Actor(anchor),
                    EffectTarget::Npc => EffectAnchor::Npc(anchor),
                };
                let mut sprites = Vec::new();
                for layer in EffectLayer::ALL {
                    sprites.extend(effect_sprites_with_clock(
                        *graphic,
                        *frame,
                        effect_anchor,
                        layer,
                        source,
                        self.clock,
                    ));
                }
                let bounds = crate::editor::preview::sprite_bounds(&sprites, source)?;
                let rect = bounds_rect(&bounds);
                if !in_rect(rect) {
                    return None;
                }
                let (prefix, offsets, default_offsets) = match target {
                    EffectTarget::Character => (
                        "character",
                        &row.character_offsets,
                        &default_row.character_offsets,
                    ),
                    EffectTarget::Npc => ("npc", &row.npc_offsets, &default_row.npc_offsets),
                };
                let frame_index = *frame as usize;
                let value = offsets.get(frame_index).copied().unwrap_or_default();
                let default_value = default_offsets
                    .get(frame_index)
                    .copied()
                    .unwrap_or_default();
                let mut fields = Vec::new();
                fields.push(OffsetFieldPair {
                    x_field: Some(format!("{prefix}_{frame_index}_x")),
                    y_field: Some(format!("{prefix}_{frame_index}_y")),
                    x_sign: 1,
                    y_sign: 1,
                });
                if all_frames {
                    let count = usize::try_from(row.frames).unwrap_or(0).max(offsets.len());
                    for index in 0..count {
                        if index == frame_index {
                            continue;
                        }
                        fields.push(OffsetFieldPair {
                            x_field: Some(format!("{prefix}_{index}_x")),
                            y_field: Some(format!("{prefix}_{index}_y")),
                            x_sign: 1,
                            y_sign: 1,
                        });
                    }
                }
                let name = first_record_name_for_graphic(project, "spells", "gfx024", *graphic)
                    .unwrap_or_else(|| "Effect".to_owned());
                Some(OffsetHit {
                    group: ClientGroup::Effect,
                    key: graphic.to_string(),
                    label: name,
                    rect,
                    value: (value.x, value.y),
                    default_value: (default_value.x, default_value.y),
                    x_sign: 1,
                    y_sign: 1,
                    fields,
                })
            }
            ClientSubject::Pose { whole_figure, .. } => {
                if (all_frames || *whole_figure)
                    && let Some(hit) = whole_figure_hit(
                        project, source, outfit, subject, &tables, &defaults, anchor,
                    )
                    && in_rect(hit.rect)
                {
                    return Some(hit);
                }
                let entries = pose_layer_entries(
                    project, source, outfit, subject, &tables, &defaults, anchor,
                )?;
                entries
                    .into_iter()
                    .rev()
                    .find(|entry| in_rect(entry.rect))
                    .map(|entry| entry.hit)
            }
            ClientSubject::Labels { actor, pose, focus } => {
                let mut boxes = label_hit_boxes(&tables, *actor, anchor, *pose, *focus);
                if let Some(focus) = focus {
                    boxes.sort_by_key(|(id, _, _)| u8::from(id != focus));
                }
                for (id, rect, label) in boxes {
                    if in_rect(rect) {
                        let value = tables.place(id);
                        let default_value = defaults.place(id);
                        return Some(OffsetHit {
                            group: ClientGroup::Place,
                            key: id.key().to_owned(),
                            label,
                            rect,
                            value: (value.x, value.y),
                            default_value: (default_value.x, default_value.y),
                            x_sign: 1,
                            y_sign: 1,
                            fields: vec![OffsetFieldPair {
                                x_field: Some("x".to_owned()),
                                y_field: Some("y".to_owned()),
                                x_sign: 1,
                                y_sign: 1,
                            }],
                        });
                    }
                }
                None
            }
            ClientSubject::Paperdoll { .. }
            | ClientSubject::Body { .. }
            | ClientSubject::GroundItem { .. }
            | ClientSubject::GoldPiles { .. }
            | ClientSubject::MapGraphic { .. }
            | ClientSubject::Picture { .. } => None,
        }
    }

    fn point_to_world(&self, project: &Project, point: (i32, i32)) -> (f64, f64) {
        let zoom = f64::from(self.zoom.clamp(ZOOM_MIN, ZOOM_MAX));
        let camera = self
            .resolved_camera(project)
            .unwrap_or_else(|| self.camera.unwrap_or((0.0, 0.0)));
        (
            camera.0 + f64::from(point.0) * 100.0 / zoom,
            camera.1 + f64::from(point.1) * 100.0 / zoom,
        )
    }

    fn subject_anchor(&self, project: &Project) -> (i32, i32) {
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache.initialized {
            return cache.anchor;
        }
        drop(cache);
        if let Some(place) = self.resolved_place(project) {
            eostudio_render::map::tile_to_view((0, 0), place.tile())
        } else {
            (0, 0)
        }
    }

    fn scene_extra_lines(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        let _ = (project, source, subject, outfit);
        if let Some(hit) = self
            .hovered_offset()
            .cloned()
            .or_else(|| self.edit.pinned.clone())
        {
            lines.extend(outline_lines(hit.rect, [255, 255, 255], 235));
            if hit.value != hit.default_value {
                let dx = hit
                    .default_value
                    .0
                    .saturating_sub(hit.value.0)
                    .saturating_mul(hit.x_sign);
                let dy = hit
                    .default_value
                    .1
                    .saturating_sub(hit.value.1)
                    .saturating_mul(hit.y_sign);
                let original = (
                    hit.rect.0.saturating_add(dx),
                    hit.rect.1.saturating_add(dy),
                    hit.rect.2,
                    hit.rect.3,
                );
                lines.extend(outline_lines(original, [165, 165, 165], 150));
            }
        }
        lines
    }

    /// Tile under a logical viewport point on the current sample map.
    pub fn place_at_point(&self, project: &Project, point: (i32, i32)) -> Option<ClientPlace> {
        let place = self.resolved_place(project)?;
        let map = project.map_documents.get(&place.map)?;
        let schema = project.map_schema()?;
        let (width, height) = map_tile_size(map, schema);
        let camera = self.resolved_camera(project)?;
        let zoom = f64::from(self.zoom.clamp(ZOOM_MIN, ZOOM_MAX));
        let world = (
            (camera.0 + f64::from(point.0) * 100.0 / zoom).floor() as i32,
            (camera.1 + f64::from(point.1) * 100.0 / zoom).floor() as i32,
        );
        let (x, y) = eostudio_render::map::view_to_tile((0, 0), world);
        (x >= 0 && y >= 0 && x < width && y < height).then_some(ClientPlace {
            map: place.map,
            x,
            y,
        })
    }

    /// Builds a fresh Client View scene for `subject` without touching the
    /// cached scene (used by direct scene tests and inspection).
    pub fn build_scene(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
    ) -> ClientScene {
        let mut map_cache = MapSceneCache::new();
        let built = self.build_scene_parts(project, source, subject, outfit, &mut map_cache);
        ClientScene {
            scene: built.scene,
            camera: built.camera,
            place: built.place,
        }
    }

    /// Produces the delta for one live refresh, reusing the cached map scene
    /// whenever only the subject's pixels/outfit changed. `painted` is the
    /// bitmap resource the Paint canvas currently writes to, so a pencil step
    /// re-uploads only that atlas texture.
    pub(crate) fn render_update(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        painted: Option<BitmapRef>,
    ) -> ClientUpdate {
        let place = self.resolved_place(project);
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let extra_lines = self.scene_extra_lines(project, source, subject, outfit);
        let key = SceneKey {
            place: place.clone(),
            view_size: self.view_size,
            camera: self.camera,
            zoom,
            playing: self.playing,
            map_frame: if self.playing {
                self.clock.map_tile_frame()
            } else {
                0
            },
            grid: self.grid,
            layer: self.layer.clone(),
            subject: SceneSubjectKind::of(subject),
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache
            .pending_key
            .as_ref()
            .is_some_and(|pending| pending != &key)
        {
            cache.pending_key = None;
            cache.pending_token = None;
        }
        if cache.pending_key.as_ref() == Some(&key) {
            return ClientUpdate::default();
        }
        let full_rebuild = !cache.initialized || cache.key.as_ref() != Some(&key);
        if full_rebuild {
            let started = Instant::now();
            let key_map = place.as_ref().map(|sample| sample.map.clone());
            if cache.map_key != key_map {
                cache.map_cache.invalidate();
                cache.map_key = key_map;
            }
            let built =
                self.build_scene_parts(project, source, subject, outfit, &mut cache.map_cache);
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            cache.last_map_build_ms = elapsed_ms;
            if built.built_map
                && elapsed_ms > ASYNC_MAP_LOAD_MS
                && let Some(place) = built.place.as_ref()
            {
                cache.slow_maps.insert(place.map.clone());
            }
            cache.key = Some(key);
            cache.scene = built.scene.clone();
            cache.camera = built.camera;
            cache.place = built.place;
            cache.anchor = built.anchor;
            cache.subject_slot = built.subject_slot;
            let mut full_scene = built.scene;
            full_scene.lines.extend(extra_lines);
            cache.initialized = true;
            cache.scene_builds += 1;
            if built.built_map {
                cache.map_builds += 1;
            }
            let mut invalidate = Vec::new();
            if let Some(bitmap) = painted {
                invalidate.push(bitmap);
            } else {
                if let Some((start, count)) = cache.subject_slot
                    && let Some(slice) = cache.scene.sprites.get(start..start + count)
                {
                    for sprite in slice {
                        if sprite.src.gfx != eostudio_render::CHARACTER_CELL_GFX
                            && !invalidate.contains(&sprite.src)
                        {
                            invalidate.push(sprite.src);
                        }
                    }
                }
                if let Some(bitmap) = subject_bitmap(subject)
                    && !invalidate.contains(&bitmap)
                {
                    invalidate.push(bitmap);
                }
            }
            return ClientUpdate {
                full: Some((full_scene, built.camera)),
                replace: None,
                invalidate,
                lines: None,
            };
        }
        let mut invalidate = Vec::new();
        let mut replace = None;
        match &key.subject {
            SceneSubjectKind::Character | SceneSubjectKind::Npc | SceneSubjectKind::GroundItem => {
                let new_sprites =
                    subject_sprites_at(project, source, outfit, subject, cache.anchor, self.clock);
                if let Some((start, count)) = cache.subject_slot {
                    let same = cache
                        .scene
                        .sprites
                        .get(start..start + count)
                        .is_some_and(|old| old == new_sprites.as_slice());
                    if !same {
                        cache
                            .scene
                            .sprites
                            .splice(start..start + count, new_sprites.clone());
                        cache.subject_slot = Some((start, new_sprites.len()));
                        replace = Some(ClientSpriteReplace {
                            start,
                            old_count: count,
                            sprites: new_sprites.clone(),
                        });
                    }
                }
                if let Some(bitmap) = painted {
                    invalidate.push(bitmap);
                } else {
                    for sprite in &new_sprites {
                        if sprite.src.gfx != eostudio_render::CHARACTER_CELL_GFX
                            && !invalidate.contains(&sprite.src)
                        {
                            invalidate.push(sprite.src);
                        }
                    }
                }
            }
            SceneSubjectKind::MapGraphic { .. } | SceneSubjectKind::Picture { .. } => {
                if let Some(bitmap) = painted.or_else(|| subject_bitmap(subject)) {
                    invalidate.push(bitmap);
                }
            }
        }
        cache.live_updates += 1;
        let mut lines = cache.scene.lines.clone();
        lines.extend(extra_lines);
        ClientUpdate {
            full: None,
            replace,
            invalidate,
            lines: Some(lines),
        }
    }

    fn build_scene_parts(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        map_cache: &mut MapSceneCache,
    ) -> BuiltClientScene {
        if let ClientSubject::Picture {
            file,
            resource,
            src_rect,
        } = subject
        {
            let built = picture_scene(source, file, *resource, *src_rect);
            return BuiltClientScene {
                scene: built.scene,
                camera: built.camera,
                place: built.place,
                anchor: (0, 0),
                subject_slot: None,
                built_map: false,
            };
        }
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let Some(place) = self.resolved_place(project) else {
            return self.plain_grass_scene(project, source, subject, outfit, zoom);
        };
        let Some(schema) = project.map_schema() else {
            return self.plain_grass_scene(project, source, subject, outfit, zoom);
        };
        let Some(map) = project.map_documents.get(&place.map) else {
            return self.plain_grass_scene(project, source, subject, outfit, zoom);
        };
        let hidden_entity_layers: Vec<String> = schema
            .map
            .as_ref()
            .map(|map_schema| {
                map_schema
                    .entity_layers
                    .iter()
                    .map(|layer| layer.key.clone())
                    .collect()
            })
            .unwrap_or_default();
        let options = MapRenderOptions {
            center: Some((0, 0)),
            animate: self.playing,
            show_editor_overlays: false,
            show_specs: false,
            show_iso_grid: self.grid,
            show_npcs: false,
            show_items: false,
            hidden_entity_layers,
            ..MapRenderOptions::default()
        };
        let camera = self
            .camera
            .unwrap_or_else(|| map_doc::camera_for_center(self.view_size, place.tile(), zoom));
        let mut hooks = SubjectHooks::new(
            project,
            source,
            outfit,
            subject,
            self.clock,
            place.tile(),
            self.layer.as_deref(),
        );
        let (scene, camera) = map_doc::build_scene_for_camera_cached_with_hooks(
            map,
            project,
            source,
            &options,
            &self.clock,
            self.playing,
            false,
            false,
            None,
            self.view_size,
            camera,
            zoom,
            map_cache,
            &mut hooks,
        );
        let anchor = eostudio_render::map::tile_to_view((0, 0), place.tile());
        BuiltClientScene {
            scene,
            camera,
            place: Some(place),
            anchor,
            subject_slot: hooks.subject_slot,
            built_map: true,
        }
    }

    fn plain_grass_scene(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        zoom: u16,
    ) -> BuiltClientScene {
        let zoom_i64 = i64::from(zoom.max(1));
        let view_w = ((i64::from(self.view_size.0.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
        let view_h = ((i64::from(self.view_size.1.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
        let ground = iso_stage::ground_tile(project, source);
        let stage = iso_stage::iso_stage(source, ground, view_w, view_h);
        let anchor = stage.anchor;
        let mut scene = stage.scene;
        scene.clear = Some(gfx_lib::CLIENT_BACKGROUND);
        let mut subject_slot = None;
        match subject {
            ClientSubject::MapGraphic {
                file,
                resource,
                src_rect,
            } => {
                if let Some((_, layer)) = resolved_layer(project, file, self.layer.as_deref()) {
                    let cells = map_graphic_cells(layer, (0, 0));
                    for (dx, dy) in cells {
                        // Plain grass has no map tiles; lay the sample cells on
                        // the isometric lattice around the centre tile.
                        let origin = (anchor.0 + 32 * (dx - dy), anchor.1 + 16 * (dx + dy));
                        push_map_graphic_sprite(
                            source, file, *resource, *src_rect, layer, origin, &mut scene,
                        );
                    }
                }
            }
            ClientSubject::Picture { .. } => {}
            _ => {
                let start = scene.sprites.len();
                let sprites =
                    subject_sprites_at(project, source, outfit, subject, anchor, self.clock);
                scene.sprites.extend(sprites);
                subject_slot = Some((start, scene.sprites.len() - start));
            }
        }
        let camera = self
            .camera
            .map_or(Camera::at(0.0, 0.0, zoom), |(x, y)| Camera::at(x, y, zoom));
        BuiltClientScene {
            scene,
            camera,
            place: None,
            anchor,
            subject_slot,
            built_map: false,
        }
    }
}

fn subject_bitmap(subject: &ClientSubject) -> Option<BitmapRef> {
    match subject {
        ClientSubject::MapGraphic { file, resource, .. }
        | ClientSubject::Picture { file, resource, .. } => bitmap_ref(file, *resource),
        _ => None,
    }
}

fn bitmap_ref(file: &str, resource: u32) -> Option<BitmapRef> {
    let gfx = gfx_lib::library_number(file).and_then(|number| u16::try_from(number).ok())?;
    Some(BitmapRef::new(gfx, resource))
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// Deterministic seeded random sample place. Chooses a good tile from a
/// random map (see `sample_place`), rerolling instead of repeating `current`
/// when another place exists.
pub fn random_place(
    project: &Project,
    current: Option<&ClientPlace>,
    seed: u64,
) -> Option<ClientPlace> {
    crate::sample_place::random_place_for(project, current, seed, None)
}

/// Default sample place: a good tile on the map whose warps lead to the most
/// different other maps (then the most warps, then key order), nearest to that
/// map's middle.
pub fn default_place(project: &Project) -> Option<ClientPlace> {
    default_place_for(project, None)
}

fn default_place_for(project: &Project, layer_key: Option<&str>) -> Option<ClientPlace> {
    let key = (project.instance_id(), layer_key.map(str::to_owned));
    let mut cache = DEFAULT_PLACE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(place) = cache.places.get(&key).cloned() {
        let valid = project.map_schema().is_some_and(|schema| {
            project.map_documents.get(&place.map).is_some_and(|map| {
                let (width, height) = map_tile_size(map, schema);
                width > 0
                    && height > 0
                    && place.x >= 0
                    && place.y >= 0
                    && place.x < width
                    && place.y < height
            })
        });
        if valid {
            return Some(place);
        }
    }
    let place = crate::sample_place::default_place_for(project, layer_key);
    *cache.searches.entry(project.instance_id()).or_default() += 1;
    match &place {
        Some(place) => {
            cache.places.insert(key, place.clone());
        }
        None => {
            cache.places.remove(&key);
        }
    }
    place
}

/// Map graphic layers that draw from `file`, in schema order.
pub fn layers_for_file<'a>(project: &'a Project, file: &str) -> Vec<(usize, &'a GraphicLayerDef)> {
    let Some(schema) = project.map_schema() else {
        return Vec::new();
    };
    let Some(map_schema) = schema.map.as_ref() else {
        return Vec::new();
    };
    map_schema
        .graphic_layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.gfx == file)
        .collect()
}

/// Layer keys the chooser offers for a map graphics library.
pub fn layer_choices(project: &Project, file: &str) -> Vec<String> {
    layers_for_file(project, file)
        .into_iter()
        .map(|(_, layer)| layer.key.clone())
        .collect()
}

/// Resolves the chosen map layer key for `file`, defaulting to the first
/// schema layer that uses the library.
pub fn resolved_layer<'a>(
    project: &'a Project,
    file: &str,
    chosen: Option<&str>,
) -> Option<(usize, &'a GraphicLayerDef)> {
    let layers = layers_for_file(project, file);
    if let Some(chosen) = chosen
        && let Some(found) = layers.iter().find(|(_, layer)| layer.key == chosen)
    {
        return Some(*found);
    }
    layers.first().copied()
}

/// The cells a map graphic subject is shown on: a 5x5 ground patch, a run of
/// three wall tiles, or one tile for every other layer.
pub fn map_graphic_cells(layer: &GraphicLayerDef, place: (i32, i32)) -> Vec<(i32, i32)> {
    if layer.pass == DrawPass::Ground {
        let mut cells = Vec::with_capacity(25);
        for dy in -2..=2 {
            for dx in -2..=2 {
                cells.push((place.0 + dx, place.1 + dy));
            }
        }
        return cells;
    }
    if layer.animation == eostudio_core::schema::AnimationRule::Wall || layer.gfx == "gfx006" {
        if layer.cell_offset_y != 0 {
            return (0..3).map(|dy| (place.0, place.1 + dy)).collect();
        }
        return (0..3).map(|dx| (place.0 + dx, place.1)).collect();
    }
    vec![place]
}

fn picture_scene(
    source: &AppBitmapSource,
    file: &str,
    resource: u32,
    src_rect: Option<IRect>,
) -> ClientScene {
    let mut scene = Scene::new();
    scene.clear = Some(gfx_lib::CLIENT_BACKGROUND);
    if let Some(gfx) = gfx_lib::library_number(file).and_then(|n| u16::try_from(n).ok()) {
        let bitmap = BitmapRef::new(gfx, resource);
        if source.size(bitmap).is_some() {
            scene.sprites.push(Sprite {
                src: bitmap,
                src_rect,
                dst: (0, 0),
                flip_x: false,
                blend: Blend::Keyed,
            });
        }
    }
    ClientScene {
        scene,
        camera: Camera::identity(),
        place: None,
    }
}

fn dim(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn push_map_graphic_sprite(
    source: &AppBitmapSource,
    file: &str,
    resource: u32,
    src_rect: Option<IRect>,
    layer: &GraphicLayerDef,
    origin: (i32, i32),
    scene: &mut Scene,
) -> bool {
    let Some(gfx) = gfx_lib::library_number(file).and_then(|n| u16::try_from(n).ok()) else {
        return false;
    };
    let bitmap = BitmapRef::new(gfx, resource);
    let Some((bitmap_w, bitmap_h)) = source.size(bitmap) else {
        return false;
    };
    let dst = match layer.anchor {
        Anchor::TopLeft => (origin.0 + layer.offset_x, origin.1 + layer.offset_y),
        Anchor::BottomCenter => (
            origin.0 + layer.offset_x - dim(bitmap_w) / 2,
            origin.1 + layer.offset_y - dim(bitmap_h),
        ),
        Anchor::BottomLeft => (
            origin.0 + layer.offset_x,
            origin.1 + layer.offset_y - dim(bitmap_h),
        ),
    };
    let blend = if layer.blend_alpha == 0 {
        Blend::Keyed
    } else {
        Blend::Alpha(layer.blend_alpha)
    };
    scene.sprites.push(Sprite {
        src: bitmap,
        src_rect,
        dst,
        flip_x: false,
        blend,
    });
    true
}

/// Builds the character appearance and equipment for paperdoll, body and
/// effect subjects. Paperdoll own pieces override their slot in the project
/// outfit; body subjects use the painted skin row on the matching gender.
fn subject_character(
    project: &Project,
    source: &AppBitmapSource,
    outfit: &OutfitSettings,
    subject: &ClientSubject,
) -> Option<(Appearance, Equipment)> {
    let clamp_skin = |skin: i64| {
        skin.clamp(
            0,
            i64::from(crate::gfx_preview::body_skins(source).max(1)).saturating_sub(1),
        )
    };
    match subject {
        ClientSubject::Paperdoll {
            kind,
            value,
            offset,
            gender,
            weapon,
            ..
        } => {
            let mut appearance = outfit.appearance(*gender);
            appearance.gender = *gender;
            appearance.skin = clamp_skin(appearance.skin);
            let own_doll = match kind {
                SheetKind::Hair => {
                    appearance.hair_style = i64::from(*value);
                    appearance.hair_color = i64::from(*offset / 4);
                    None
                }
                SheetKind::Boots => {
                    Some(DollGraphic::with_slot(i64::from(*value), EquipSlot::Boots))
                }
                SheetKind::Armor => {
                    Some(DollGraphic::with_slot(i64::from(*value), EquipSlot::Armor))
                }
                SheetKind::Hat => Some(DollGraphic::with_slot(i64::from(*value), EquipSlot::Hat)),
                SheetKind::Weapon => {
                    Some(DollGraphic::with_slot(i64::from(*value), EquipSlot::Weapon))
                }
                SheetKind::Shield => {
                    Some(DollGraphic::with_slot(i64::from(*value), EquipSlot::Shield))
                }
                _ => None,
            };
            let mut equipment = outfit.equipment(project, own_doll);
            crate::gfx_preview::apply_preview_weapon(
                &mut equipment,
                *kind == SheetKind::Weapon,
                *weapon,
            );
            Some((appearance, equipment))
        }
        ClientSubject::Body {
            skin,
            gender,
            weapon,
            ..
        } => {
            let mut appearance = outfit.appearance(*gender);
            appearance.gender = *gender;
            appearance.skin = clamp_skin(i64::from(*skin));
            let mut equipment = outfit.equipment(project, None);
            crate::gfx_preview::apply_preview_weapon(&mut equipment, false, *weapon);
            Some((appearance, equipment))
        }
        ClientSubject::Effect { .. } => {
            let mut appearance = outfit.appearance(Gender::Female);
            appearance.skin = clamp_skin(appearance.skin);
            Some((appearance, outfit.equipment(project, None)))
        }
        ClientSubject::Pose { gender, .. } => {
            let gender = match gender {
                PoseGender::Male => Gender::Male,
                PoseGender::Female => Gender::Female,
            };
            let dressed = dressed_outfit(project, outfit);
            let mut appearance = dressed.appearance(gender);
            appearance.gender = gender;
            appearance.skin = clamp_skin(appearance.skin);
            Some((appearance, dressed.equipment(project, None)))
        }
        ClientSubject::Labels {
            actor: LabelActor::Player,
            ..
        } => {
            let dressed = dressed_outfit(project, outfit);
            let mut appearance = dressed.appearance(Gender::Female);
            appearance.skin = clamp_skin(appearance.skin);
            Some((appearance, dressed.equipment(project, None)))
        }
        _ => None,
    }
}

fn subject_sprites_at(
    project: &Project,
    source: &AppBitmapSource,
    outfit: &OutfitSettings,
    subject: &ClientSubject,
    anchor: (i32, i32),
    clock: Clock,
) -> Vec<Sprite> {
    match subject {
        ClientSubject::Npc {
            graphic,
            direction,
            action,
            frame,
        } => npc_sprites(*graphic, *direction, *action, *frame, anchor, None, source),
        ClientSubject::Paperdoll {
            direction,
            action,
            frame,
            ..
        }
        | ClientSubject::Body {
            direction,
            action,
            frame,
            ..
        }
        | ClientSubject::Pose {
            direction,
            action,
            frame,
            ..
        } => match subject_character(project, source, outfit, subject) {
            Some((appearance, equipment)) => {
                let mut sprites = character_sprites(
                    appearance, equipment, *direction, *action, *frame, anchor, source,
                );
                // `K/TMainForm.cpp:1850-1879`: melee swing on attack frames 2+.
                if *action == CharacterAction::Attack
                    && *frame >= 2
                    && let Some(weapon) = equipment.weapon
                {
                    sprites.extend(swing_effect_sprites(
                        source,
                        weapon.value,
                        *direction,
                        anchor,
                    ));
                }
                sprites
            }
            None => Vec::new(),
        },
        ClientSubject::GroundItem { graphic } => {
            ground_item_sprites(source, *graphic, 1, false, anchor)
        }
        ClientSubject::Effect {
            graphic,
            frame,
            target,
            ..
        } => {
            let effect_anchor = match target {
                EffectTarget::Character => EffectAnchor::Actor(anchor),
                EffectTarget::Npc => EffectAnchor::Npc(anchor),
            };
            let mut sprites = effect_sprites_with_clock(
                *graphic,
                *frame,
                effect_anchor,
                EffectLayer::Behind,
                source,
                clock,
            );
            match target {
                EffectTarget::Character => {
                    if let Some((appearance, equipment)) =
                        subject_character(project, source, outfit, subject)
                    {
                        sprites.extend(character_sprites(
                            appearance,
                            equipment,
                            Direction::Down,
                            CharacterAction::Stand,
                            0,
                            anchor,
                            source,
                        ));
                    }
                }
                EffectTarget::Npc => {
                    sprites.extend(npc_sprites(
                        1,
                        Direction::Down,
                        NpcAction::Stand,
                        0,
                        anchor,
                        None,
                        source,
                    ));
                }
            }
            for layer in [EffectLayer::Blend, EffectLayer::Front] {
                sprites.extend(effect_sprites_with_clock(
                    *graphic,
                    *frame,
                    effect_anchor,
                    layer,
                    source,
                    clock,
                ));
            }
            sprites
        }
        ClientSubject::Labels { actor, pose, focus } => {
            let tables = source.client_tables();
            let mut sprites = Vec::new();
            match actor {
                LabelActor::Npc => {
                    sprites.extend(npc_sprites(
                        NPC_LABEL_GRAPHIC,
                        Direction::Down,
                        NpcAction::Stand,
                        0,
                        anchor,
                        None,
                        source,
                    ));
                }
                LabelActor::Player => {
                    if let Some((appearance, equipment)) =
                        subject_character(project, source, outfit, subject)
                    {
                        let action = match pose {
                            HealthBarPose::Normal => CharacterAction::Stand,
                            HealthBarPose::Floor => CharacterAction::SitFloor,
                            HealthBarPose::Chair => CharacterAction::SitChair,
                        };
                        sprites.extend(character_sprites(
                            appearance,
                            equipment,
                            Direction::Down,
                            action,
                            0,
                            anchor,
                            source,
                        ));
                    }
                }
            }
            sprites.extend(label_sprites(
                project, source, &tables, *actor, anchor, *pose, *focus,
            ));
            sprites
        }
        ClientSubject::GoldPiles { .. } => {
            let tables = source.client_tables();
            let count = tables.gold.len();
            let mut sprites = Vec::new();
            for (index, pile) in tables.gold.iter().enumerate() {
                let dx = (index as i32 - (count as i32 - 1) / 2).saturating_mul(32);
                let origin = (anchor.0.saturating_add(dx), anchor.1);
                sprites.extend(ground_item_sprites(
                    source,
                    1,
                    pile.min_amount.max(1),
                    true,
                    origin,
                ));
            }
            sprites
        }
        ClientSubject::MapGraphic { .. } | ClientSubject::Picture { .. } => Vec::new(),
    }
}

fn default_client_tables(preset: &str) -> Arc<ClientTables> {
    if preset == "0.0.28" {
        defaults_0028_shared()
    } else {
        defaults_03x_shared()
    }
}

fn bounds_rect(bounds: &crate::editor::preview::SpriteBounds) -> (i32, i32, i32, i32) {
    let x = bounds.min_x.floor() as i32;
    let y = bounds.min_y.floor() as i32;
    let right = bounds.max_x.ceil() as i32;
    let bottom = bounds.max_y.ceil() as i32;
    (x, y, (right - x).max(1), (bottom - y).max(1))
}

fn graphic_field_value(
    project: &Project,
    table: &str,
    record: &eostudio_core::record::Record,
    gfx_file: &str,
) -> Option<i64> {
    let schema = project.schema(table)?;
    for field in &schema.fields {
        if field.roles.iter().any(|role| {
            matches!(
                role,
                eostudio_core::schema::Role::Graphic(Some(file)) if file.as_str() == gfx_file
            )
        }) && let Some(eostudio_core::record::Value::Int(value)) = record.get(&field.name)
        {
            return Some(*value);
        }
    }
    None
}

fn first_record_name_for_graphic(
    project: &Project,
    table: &str,
    gfx_file: &str,
    graphic: i64,
) -> Option<String> {
    let records = project.tables.get(table)?;
    let key = records.iter().find_map(|(key, record)| {
        (graphic_field_value(project, table, record, gfx_file) == Some(graphic))
            .then_some(key.clone())
    })?;
    Some(crate::display::record_name(project, table, &key))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoseLayer {
    Hair,
    Body,
    Boots,
    Armor,
    Hat,
    HandShield,
    BackItem,
    Kind,
    KindLate,
}

impl PoseLayer {
    fn field(self) -> (&'static str, &'static str) {
        match self {
            Self::Hair => ("hair", "Hair"),
            Self::Body => ("body", "Body"),
            Self::Boots => ("boots", "Boots"),
            Self::Armor => ("armor", "Armor"),
            Self::Hat => ("hat", "Hat"),
            Self::HandShield => ("hand_shield", "Held Shield"),
            Self::BackItem => ("back_item", "Back Item"),
            Self::Kind => ("kind", "Extra Part (First)"),
            Self::KindLate => ("kind_late", "Extra Part (Second)"),
        }
    }

    fn offset(
        self,
        offsets: &eostudio_core::client_tables::PoseOffsets,
    ) -> eostudio_core::client_tables::Point {
        match self {
            Self::Hair => offsets.hair,
            Self::Body => offsets.body,
            Self::Boots => offsets.boots,
            Self::Armor => offsets.armor,
            Self::Hat => offsets.hat,
            Self::HandShield => offsets.hand_shield,
            Self::BackItem => offsets.back_item,
            Self::Kind => offsets.kind,
            Self::KindLate => offsets.kind_late,
        }
    }
}

fn pose_layer_of(
    layer: &eostudio_render::CharacterLayer,
    tables: &ClientTables,
    equipment: &Equipment,
    pose: PoseAction,
    frame: u8,
) -> Option<PoseLayer> {
    let layer = match layer.gfx {
        8 if layer.resource == 109 => {
            if pose == PoseAction::Walk && frame >= 2 {
                PoseLayer::KindLate
            } else {
                PoseLayer::Kind
            }
        }
        8 => PoseLayer::Body,
        9 | 10 => PoseLayer::Hair,
        11 | 12 => PoseLayer::Boots,
        13 | 14 => PoseLayer::Armor,
        15 | 16 => PoseLayer::Hat,
        17 | 18 => return None,
        19 | 20 => {
            let on_back = equipment
                .shield
                .and_then(|doll| tables.shield(doll.value))
                .is_some_and(|row| row.on_back);
            if on_back {
                PoseLayer::BackItem
            } else {
                PoseLayer::HandShield
            }
        }
        _ => return None,
    };
    Some(layer)
}

fn whole_figure_screen_action(pose: PoseAction) -> ScreenAction {
    match pose {
        PoseAction::Stand => ScreenAction::Stand,
        PoseAction::Walk => ScreenAction::WalkBase,
        PoseAction::Attack1 => ScreenAction::Stand,
        PoseAction::Attack2 => ScreenAction::MeleeAttack,
        PoseAction::Ranged => ScreenAction::RangedAttack,
        PoseAction::Cast => ScreenAction::Stand,
        PoseAction::Chair => ScreenAction::SitChair,
        PoseAction::Floor => ScreenAction::SitFloor,
    }
}

fn whole_figure_hit(
    project: &Project,
    source: &AppBitmapSource,
    outfit: &OutfitSettings,
    subject: &ClientSubject,
    tables: &ClientTables,
    defaults: &ClientTables,
    anchor: (i32, i32),
) -> Option<OffsetHit> {
    let ClientSubject::Pose {
        pose,
        direction,
        action,
        frame,
        ..
    } = subject
    else {
        return None;
    };
    let (appearance, equipment) = subject_character(project, source, outfit, subject)?;
    let sprites = character_sprites(
        appearance, equipment, *direction, *action, *frame, anchor, source,
    );
    let cell = sprites.first()?;
    let rect = (
        cell.dst.0,
        cell.dst.1,
        eostudio_render::PLAYER_FRAME_WIDTH,
        eostudio_render::PLAYER_FRAME_HEIGHT,
    );
    let screen_action = whole_figure_screen_action(*pose);
    let direction_index = usize::from(direction.as_u8());
    let direction_key = DIRECTION_KEYS
        .get(direction_index)
        .copied()
        .unwrap_or("down");
    let key = format!("{}.{}", screen_action.key(), direction_key);
    let row = tables
        .screen
        .iter()
        .find(|row| row.action == screen_action && usize::from(row.direction) == direction_index)?;
    let default_row = defaults
        .screen
        .iter()
        .find(|row| row.action == screen_action && usize::from(row.direction) == direction_index)?;
    Some(OffsetHit {
        group: ClientGroup::Screen,
        key,
        label: "Whole Figure".to_owned(),
        rect,
        value: (row.x, row.y),
        default_value: (default_row.x, default_row.y),
        x_sign: 1,
        y_sign: 1,
        fields: vec![OffsetFieldPair {
            x_field: Some("x".to_owned()),
            y_field: Some("y".to_owned()),
            x_sign: 1,
            y_sign: 1,
        }],
    })
}

struct PoseLayerEntry {
    layer: PoseLayer,
    rect: (i32, i32, i32, i32),
    hit: OffsetHit,
}

fn pose_layer_entries(
    project: &Project,
    source: &AppBitmapSource,
    outfit: &OutfitSettings,
    subject: &ClientSubject,
    tables: &ClientTables,
    defaults: &ClientTables,
    anchor: (i32, i32),
) -> Option<Vec<PoseLayerEntry>> {
    let ClientSubject::Pose {
        pose,
        side,
        gender,
        direction,
        action,
        frame,
        ..
    } = subject
    else {
        return None;
    };
    let (appearance, equipment) = subject_character(project, source, outfit, subject)?;
    let cell_sprites = character_sprites(
        appearance, equipment, *direction, *action, *frame, anchor, source,
    );
    let cell = cell_sprites.first()?;
    let layers = eostudio_render::character_layer_plan(
        tables, appearance, equipment, *direction, *action, *frame,
    );
    let row = tables.pose(*pose, *side, *gender)?;
    let default_row = defaults.pose(*pose, *side, *gender)?;
    let x_sign = if direction.is_mirrored() { -1 } else { 1 };
    let mut entries = Vec::new();
    for layer in &layers {
        let Some(pose_layer) = pose_layer_of(layer, tables, &equipment, *pose, *frame) else {
            continue;
        };
        let (width, height) = match layer.crop {
            Some(crop) if crop.width > 0 && crop.height > 0 => (crop.width, crop.height),
            _ => match source.size(layer.bitmap()) {
                Some((w, h)) => (i32::try_from(w).unwrap_or(0), i32::try_from(h).unwrap_or(0)),
                None => continue,
            },
        };
        let (x, y) = if cell.flip_x {
            (
                cell.dst
                    .0
                    .saturating_add(eostudio_render::PLAYER_FRAME_WIDTH)
                    .saturating_sub(layer.offset.0)
                    .saturating_sub(width),
                cell.dst.1.saturating_add(layer.offset.1),
            )
        } else {
            (
                cell.dst.0.saturating_add(layer.offset.0),
                cell.dst.1.saturating_add(layer.offset.1),
            )
        };
        let rect = (x, y, width, height);
        let value = pose_layer.offset(&row.offsets);
        let default_value = pose_layer.offset(&default_row.offsets);
        let (prefix, label) = pose_layer.field();
        entries.push(PoseLayerEntry {
            layer: pose_layer,
            rect,
            hit: OffsetHit {
                group: ClientGroup::Pose,
                key: format!("{}.{}.{}", pose.key(), side.key(), gender.key()),
                label: label.to_owned(),
                rect,
                value: (value.x, value.y),
                default_value: (default_value.x, default_value.y),
                x_sign,
                y_sign: 1,
                fields: vec![OffsetFieldPair {
                    x_field: Some(format!("{prefix}_x")),
                    y_field: Some(format!("{prefix}_y")),
                    x_sign,
                    y_sign: 1,
                }],
            },
        });
    }
    Some(entries)
}

type LabelBox = (PlaceId, (i32, i32, i32, i32), String);

const NPC_LABEL_GRAPHIC: i64 = 4;
const NPC_SAMPLE_NAME: &str = "Guard";
const PLAYER_SAMPLE_NAME: &str = "Hero";
const PLAYER_SAMPLE_TEXT: &str = "AFK";
const BALLOON_SAMPLE_TEXT: &str = "Hello!";
const SAMPLE_DAMAGE_DIGITS: [u8; 2] = [1, 2];
const CLIENT_LABEL_FONT: &[u8] =
    include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const OUTLINE_GREY: [u8; 4] = [16, 16, 16, 255];

#[derive(Debug, Clone)]
struct TextMask {
    width: i32,
    height: i32,
    pixels: Vec<bool>,
}

impl TextMask {
    fn at(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return false;
        }
        self.pixels[y as usize * self.width as usize + x as usize]
    }
}

fn client_label_font() -> Option<&'static bevel::Font> {
    static FONT: OnceLock<Option<bevel::Font>> = OnceLock::new();
    FONT.get_or_init(|| bevel::Font::from_bytes(CLIENT_LABEL_FONT).ok())
        .as_ref()
}

fn render_text_mask(text: &str) -> Option<TextMask> {
    let font = client_label_font()?;
    let image = font.render_line(text, 8, false, bevel::Color::rgb(0xffffff));
    let width = i32::try_from(image.width()).ok()?;
    let height = i32::try_from(image.height()).ok()?;
    let pixels = image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3] >= 80)
        .collect();
    Some(TextMask {
        width,
        height,
        pixels,
    })
}

static TEXT_MASKS: LazyLock<HashMap<&'static str, TextMask>> = LazyLock::new(|| {
    let mut masks = HashMap::new();
    for text in [
        NPC_SAMPLE_NAME,
        PLAYER_SAMPLE_NAME,
        PLAYER_SAMPLE_TEXT,
        BALLOON_SAMPLE_TEXT,
    ] {
        if let Some(mask) = render_text_mask(text) {
            masks.insert(text, mask);
        }
    }
    masks
});

fn sample_text_mask(text: &'static str) -> Option<&'static TextMask> {
    TEXT_MASKS.get(text)
}

fn keyed_picture(width: i32, height: i32) -> Rgba8 {
    Rgba8::filled(
        u32::try_from(width.max(1)).unwrap_or(1),
        u32::try_from(height.max(1)).unwrap_or(1),
        [0, 0, 0, 255],
    )
}

/// Text with a one-pixel outline, ready for a keyed client sprite.
fn outlined_text_picture(mask: &TextMask) -> Rgba8 {
    let width = mask.width + 2;
    let height = mask.height + 2;
    let mut picture = keyed_picture(width, height);
    let mut body = vec![false; (width * height) as usize];
    for y in 0..mask.height {
        for x in 0..mask.width {
            if mask.at(x, y) {
                body[((y + 1) * width + (x + 1)) as usize] = true;
            }
        }
    }
    for y in 0..height {
        for x in 0..width {
            if body[(y * width + x) as usize] {
                picture.set_pixel(x as u32, y as u32, [255, 255, 255, 255]);
            }
        }
    }
    for y in 0..height {
        for x in 0..width {
            if body[(y * width + x) as usize] {
                continue;
            }
            let mut next_to_text = false;
            for dy in -1..=1i32 {
                for dx in -1..=1i32 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx >= 0
                        && ny >= 0
                        && nx < width
                        && ny < height
                        && body[(ny * width + nx) as usize]
                    {
                        next_to_text = true;
                    }
                }
            }
            if next_to_text {
                picture.set_pixel(x as u32, y as u32, OUTLINE_GREY);
            }
        }
    }
    picture
}

fn rounded_rect_pixel(x: i32, y: i32, width: i32, height: i32, radius: i32) -> bool {
    if x < 0 || y < 0 || x >= width || y >= height {
        return false;
    }
    let rx = radius.min(width / 2);
    let ry = radius.min(height / 2);
    if rx <= 0 || ry <= 0 {
        return true;
    }
    let dx = if x < rx {
        rx - 1 - x
    } else if x >= width - rx {
        x - (width - rx)
    } else {
        0
    };
    let dy = if y < ry {
        ry - 1 - y
    } else if y >= height - ry {
        y - (height - ry)
    } else {
        0
    };
    dx * dx + dy * dy <= rx * rx
}

struct BalloonPicture {
    fill: Rgba8,
    text: Rgba8,
    width: i32,
    height: i32,
    text_width: i32,
    text_height: i32,
}

fn balloon_picture(mask: &TextMask) -> BalloonPicture {
    let text_width = mask.width;
    let text_height = mask.height + 1;
    let width = text_width + 16;
    let height = text_height + 13;
    let box_width = text_width + 15;
    let box_height = text_height + 9;
    let mut shape = vec![false; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let mut inside = rounded_rect_pixel(x, y, box_width, box_height, 10);
            if !inside {
                let cx = (box_width - 1) / 2;
                let tail_y = y - (text_height + 8);
                if (0..=4).contains(&tail_y) {
                    let (left, right) = match tail_y {
                        0 => (cx - 2, cx + 2),
                        1 => (cx - 1, cx + 2),
                        _ => (cx - 1, cx + 1),
                    };
                    inside = x >= left && x <= right;
                }
            }
            if inside {
                shape[(y * width + x) as usize] = true;
            }
        }
    }
    let mut fill = keyed_picture(width, height);
    let mut text = keyed_picture(width, height);
    for y in 0..height {
        for x in 0..width {
            if !shape[(y * width + x) as usize] {
                continue;
            }
            fill.set_pixel(x as u32, y as u32, [255, 255, 255, 255]);
            let edge = x == 0
                || y == 0
                || x + 1 >= width
                || y + 1 >= height
                || !shape[(y * width + x - 1) as usize]
                || !shape[(y * width + x + 1) as usize]
                || !shape[((y - 1) * width + x) as usize]
                || !shape[((y + 1) * width + x) as usize];
            if edge {
                text.set_pixel(x as u32, y as u32, OUTLINE_GREY);
            }
        }
    }
    for y in 0..mask.height {
        for x in 0..mask.width {
            if !mask.at(x, y) {
                continue;
            }
            let px = x + 7;
            let py = y + 5;
            if px >= 0 && py >= 0 && px < width && py < height {
                text.set_pixel(px as u32, py as u32, OUTLINE_GREY);
            }
        }
    }
    BalloonPicture {
        fill,
        text,
        width,
        height,
        text_width,
        text_height,
    }
}

#[derive(Debug, Clone, Copy)]
enum LabelItemKind {
    Name {
        pos: (i32, i32),
        mask: &'static str,
    },
    TextLabel {
        pos: (i32, i32),
        mask: &'static str,
    },
    Balloon {
        pos: (i32, i32),
        mask: &'static str,
        bubble: (i32, i32),
    },
    Health {
        target: HealthBarTarget,
        pose: HealthBarPose,
        origin: (i32, i32),
    },
    DamageMiss {
        origin: (i32, i32),
        place_id: PlaceId,
    },
    DamageDigits {
        origin: (i32, i32),
        place_id: PlaceId,
    },
    Emote {
        dst: (i32, i32),
    },
}

#[derive(Debug, Clone, Copy)]
struct LabelItem {
    id: PlaceId,
    rect: (i32, i32, i32, i32),
    kind: LabelItemKind,
}

fn player_damage_places(pose: HealthBarPose, miss: bool) -> (PlaceId, PlaceId) {
    match (miss, pose) {
        (true, HealthBarPose::Normal) => (PlaceId::PlayerDamageMiss, PlaceId::PlayerDamageMiss),
        (true, HealthBarPose::Floor) => (
            PlaceId::PlayerDamageFloorMiss,
            PlaceId::PlayerDamageFloorMiss,
        ),
        (true, HealthBarPose::Chair) => (
            PlaceId::PlayerDamageChairMiss,
            PlaceId::PlayerDamageChairMiss,
        ),
        (false, HealthBarPose::Normal) => {
            (PlaceId::PlayerDamageDigits, PlaceId::PlayerDamageDigits)
        }
        (false, HealthBarPose::Floor) => (
            PlaceId::PlayerDamageFloorDigits,
            PlaceId::PlayerDamageFloorDigits,
        ),
        (false, HealthBarPose::Chair) => (
            PlaceId::PlayerDamageChairDigits,
            PlaceId::PlayerDamageChairDigits,
        ),
    }
}

fn label_layout(
    tables: &ClientTables,
    actor: LabelActor,
    anchor: (i32, i32),
    pose: HealthBarPose,
    focus: Option<PlaceId>,
) -> Vec<LabelItem> {
    let mut items = Vec::new();
    let placeholder = TextMask {
        width: 1,
        height: 1,
        pixels: vec![true],
    };
    let name_mask = sample_text_mask(match actor {
        LabelActor::Npc => NPC_SAMPLE_NAME,
        LabelActor::Player => PLAYER_SAMPLE_NAME,
    })
    .unwrap_or(&placeholder);
    let balloon_mask = sample_text_mask(BALLOON_SAMPLE_TEXT).unwrap_or(&placeholder);
    match actor {
        LabelActor::Npc => {
            let head = tables
                .npc(NPC_LABEL_GRAPHIC)
                .map_or(0, |row| row.name_height);
            let npc_anchor = tables.place(PlaceId::NpcAnchor);
            let damage_origin = (
                anchor.0.saturating_add(npc_anchor.x),
                anchor.1.saturating_add(npc_anchor.y).saturating_sub(head),
            );
            let health_place = tables.place(PlaceId::NpcHealth);
            let health_rect = (
                damage_origin.0.saturating_add(health_place.x),
                damage_origin.1.saturating_add(health_place.y),
                40,
                7,
            );
            if matches!(focus, Some(PlaceId::NpcHealth | PlaceId::NpcHealthFill)) {
                items.push(LabelItem {
                    id: PlaceId::NpcHealth,
                    rect: health_rect,
                    kind: LabelItemKind::Health {
                        target: HealthBarTarget::Npc,
                        pose: HealthBarPose::Normal,
                        origin: damage_origin,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::NpcDamageMiss)) {
                let place = tables.place(PlaceId::NpcDamageMiss);
                let rect = (
                    damage_origin.0.saturating_add(place.x),
                    damage_origin.1.saturating_add(place.y),
                    29,
                    10,
                );
                items.push(LabelItem {
                    id: PlaceId::NpcDamageMiss,
                    rect,
                    kind: LabelItemKind::DamageMiss {
                        origin: damage_origin,
                        place_id: PlaceId::NpcDamageMiss,
                    },
                });
            } else if matches!(focus, Some(PlaceId::NpcDamageDigits)) {
                let place = tables.place(PlaceId::NpcDamageDigits);
                let step = tables.constant(ClientConstant::DamageDigitStep).max(1) as i32;
                let digits = SAMPLE_DAMAGE_DIGITS.len() as i32;
                let rect = (
                    damage_origin.0.saturating_add(place.x),
                    damage_origin.1.saturating_add(place.y),
                    9 + step * (digits - 1),
                    10,
                );
                items.push(LabelItem {
                    id: PlaceId::NpcDamageDigits,
                    rect,
                    kind: LabelItemKind::DamageDigits {
                        origin: damage_origin,
                        place_id: PlaceId::NpcDamageDigits,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::NpcName)) {
                let name_pos = npc_name_position(tables, anchor, head, name_mask.width, 20);
                items.push(LabelItem {
                    id: PlaceId::NpcName,
                    rect: (
                        name_pos.0,
                        name_pos.1 - 1,
                        name_mask.width + 2,
                        name_mask.height + 2,
                    ),
                    kind: LabelItemKind::Name {
                        pos: name_pos,
                        mask: NPC_SAMPLE_NAME,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::NpcBalloon)) {
                let balloon_pos = npc_balloon_position(
                    tables,
                    anchor,
                    head,
                    balloon_mask.width,
                    balloon_mask.height + 1,
                );
                items.push(LabelItem {
                    id: PlaceId::NpcBalloon,
                    rect: (
                        balloon_pos.0,
                        balloon_pos.1,
                        balloon_mask.width + 16,
                        balloon_mask.height + 1 + 13,
                    ),
                    kind: LabelItemKind::Balloon {
                        pos: balloon_pos,
                        mask: BALLOON_SAMPLE_TEXT,
                        bubble: (balloon_mask.width + 16, balloon_mask.height + 1 + 13),
                    },
                });
            }
        }
        LabelActor::Player => {
            let gender = 0;
            let char_anchor = tables.place(PlaceId::CharacterAnchor);
            let damage_origin = (
                anchor.0.saturating_add(char_anchor.x),
                anchor.1.saturating_add(char_anchor.y),
            );
            let health_id = match pose {
                HealthBarPose::Normal => PlaceId::PlayerHealth,
                HealthBarPose::Floor => PlaceId::PlayerHealthFloor,
                HealthBarPose::Chair => PlaceId::PlayerHealthChair,
            };
            let health_place = tables.place(health_id);
            let health_rect = (
                damage_origin.0.saturating_add(health_place.x),
                damage_origin.1.saturating_add(health_place.y),
                40,
                7,
            );
            let health_focused = matches!(
                focus,
                Some(
                    PlaceId::PlayerHealth
                        | PlaceId::PlayerHealthFloor
                        | PlaceId::PlayerHealthChair
                        | PlaceId::PlayerHealthFill
                )
            );
            if health_focused {
                items.push(LabelItem {
                    id: health_id,
                    rect: health_rect,
                    kind: LabelItemKind::Health {
                        target: HealthBarTarget::Player,
                        pose,
                        origin: damage_origin,
                    },
                });
            }
            let miss_selected = matches!(
                focus,
                Some(
                    PlaceId::PlayerDamageMiss
                        | PlaceId::PlayerDamageFloorMiss
                        | PlaceId::PlayerDamageChairMiss
                )
            );
            if miss_selected {
                let (place_id, _) = player_damage_places(pose, true);
                let place = tables.place(place_id);
                let rect = (
                    damage_origin.0.saturating_add(place.x),
                    damage_origin.1.saturating_add(place.y),
                    29,
                    10,
                );
                items.push(LabelItem {
                    id: place_id,
                    rect,
                    kind: LabelItemKind::DamageMiss {
                        origin: damage_origin,
                        place_id,
                    },
                });
            } else if matches!(
                focus,
                Some(
                    PlaceId::PlayerDamageDigits
                        | PlaceId::PlayerDamageFloorDigits
                        | PlaceId::PlayerDamageChairDigits
                )
            ) {
                let (place_id, _) = player_damage_places(pose, false);
                let place = tables.place(place_id);
                let step = tables.constant(ClientConstant::DamageDigitStep).max(1) as i32;
                let digits = SAMPLE_DAMAGE_DIGITS.len() as i32;
                let rect = (
                    damage_origin.0.saturating_add(place.x),
                    damage_origin.1.saturating_add(place.y),
                    9 + step * (digits - 1),
                    10,
                );
                items.push(LabelItem {
                    id: place_id,
                    rect,
                    kind: LabelItemKind::DamageDigits {
                        origin: damage_origin,
                        place_id,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::PlayerName)) {
                let name_pos = player_name_position(tables, anchor, gender, name_mask.width, 20);
                items.push(LabelItem {
                    id: PlaceId::PlayerName,
                    rect: (
                        name_pos.0,
                        name_pos.1 - 1,
                        name_mask.width + 2,
                        name_mask.height + 2,
                    ),
                    kind: LabelItemKind::Name {
                        pos: name_pos,
                        mask: PLAYER_SAMPLE_NAME,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::PlayerText)) {
                let text_mask = sample_text_mask(PLAYER_SAMPLE_TEXT).unwrap_or(&placeholder);
                let text_pos = player_text_position(
                    tables,
                    anchor,
                    gender,
                    text_mask.width + 4,
                    text_mask.height + 1,
                );
                items.push(LabelItem {
                    id: PlaceId::PlayerText,
                    rect: (
                        text_pos.0,
                        text_pos.1 - 1,
                        text_mask.width + 2,
                        text_mask.height + 2,
                    ),
                    kind: LabelItemKind::TextLabel {
                        pos: (text_pos.0, text_pos.1),
                        mask: PLAYER_SAMPLE_TEXT,
                    },
                });
            }
            if matches!(focus, Some(PlaceId::PlayerBalloon)) {
                let balloon_pos = player_balloon_position(
                    tables,
                    anchor,
                    gender,
                    balloon_mask.width,
                    balloon_mask.height + 1,
                );
                items.push(LabelItem {
                    id: PlaceId::PlayerBalloon,
                    rect: (
                        balloon_pos.0,
                        balloon_pos.1,
                        balloon_mask.width + 16,
                        balloon_mask.height + 1 + 13,
                    ),
                    kind: LabelItemKind::Balloon {
                        pos: balloon_pos,
                        mask: BALLOON_SAMPLE_TEXT,
                        bubble: (balloon_mask.width + 16, balloon_mask.height + 1 + 13),
                    },
                });
            }
            if matches!(focus, Some(PlaceId::EmoteAnchor)) {
                let place = tables.place(PlaceId::EmoteAnchor);
                let size = tables
                    .constant(ClientConstant::EmoteFrameSize)
                    .clamp(1, i64::from(i32::MAX)) as i32;
                let dst = (
                    anchor.0.saturating_add(place.x),
                    anchor.1.saturating_add(place.y),
                );
                items.push(LabelItem {
                    id: PlaceId::EmoteAnchor,
                    rect: (dst.0, dst.1, size, size),
                    kind: LabelItemKind::Emote { dst },
                });
            }
        }
    }
    items
}

fn label_hit_boxes(
    tables: &ClientTables,
    actor: LabelActor,
    anchor: (i32, i32),
    pose: HealthBarPose,
    focus: Option<PlaceId>,
) -> Vec<LabelBox> {
    label_layout(tables, actor, anchor, pose, focus)
        .into_iter()
        .map(|item| (item.id, item.rect, item.id.label().to_owned()))
        .collect()
}

fn label_sprites(
    _project: &Project,
    source: &AppBitmapSource,
    tables: &ClientTables,
    actor: LabelActor,
    anchor: (i32, i32),
    pose: HealthBarPose,
    focus: Option<PlaceId>,
) -> Vec<Sprite> {
    let mut sprites = Vec::new();
    for item in label_layout(tables, actor, anchor, pose, focus) {
        match item.kind {
            LabelItemKind::Name { pos, mask } | LabelItemKind::TextLabel { pos, mask } => {
                let Some(text_mask) = sample_text_mask(mask) else {
                    continue;
                };
                let picture = outlined_text_picture(text_mask);
                let src = source.register_synthetic_bitmap(&picture);
                sprites.push(Sprite {
                    src,
                    src_rect: None,
                    dst: (pos.0, pos.1 - 1),
                    flip_x: false,
                    blend: Blend::Keyed,
                });
            }
            LabelItemKind::Balloon {
                pos,
                mask,
                bubble: _,
            } => {
                let Some(text_mask) = sample_text_mask(mask) else {
                    continue;
                };
                let picture = balloon_picture(text_mask);
                let fill = source.register_synthetic_bitmap(&picture.fill);
                let text = source.register_synthetic_bitmap(&picture.text);
                sprites.push(Sprite {
                    src: fill,
                    src_rect: None,
                    dst: pos,
                    flip_x: false,
                    blend: Blend::Alpha(160),
                });
                sprites.push(Sprite {
                    src: text,
                    src_rect: None,
                    dst: pos,
                    flip_x: false,
                    blend: Blend::Keyed,
                });
                let _ = (
                    picture.width,
                    picture.height,
                    picture.text_width,
                    picture.text_height,
                );
            }
            LabelItemKind::Health {
                target,
                pose,
                origin,
            } => {
                sprites.extend(health_bar_sprites(source, target, pose, origin, 50, 0));
            }
            LabelItemKind::DamageMiss { origin, place_id } => {
                let place = tables.place(place_id);
                sprites.push(Sprite {
                    src: HUD_SHEET,
                    src_rect: Some(IRect::new(132, 28, 29, 10)),
                    dst: (
                        origin.0.saturating_add(place.x),
                        origin.1.saturating_add(place.y),
                    ),
                    flip_x: false,
                    blend: Blend::Keyed,
                });
            }
            LabelItemKind::DamageDigits { origin, place_id } => {
                let place = tables.place(place_id);
                let step = tables.constant(ClientConstant::DamageDigitStep).max(1) as i32;
                for (index, digit) in SAMPLE_DAMAGE_DIGITS.iter().enumerate() {
                    let digit = i32::from(*digit).clamp(0, 9);
                    sprites.push(Sprite {
                        src: HUD_SHEET,
                        src_rect: Some(IRect::new(40 + 9 * digit, 28, 9, 10)),
                        dst: (
                            origin
                                .0
                                .saturating_add(place.x)
                                .saturating_add(index as i32 * step),
                            origin.1.saturating_add(place.y),
                        ),
                        flip_x: false,
                        blend: Blend::Keyed,
                    });
                }
            }
            LabelItemKind::Emote { dst } => {
                if let Some(src_rect) = emote_bubble_rect(1, 0) {
                    sprites.push(Sprite {
                        src: EMOTE_SHEET,
                        src_rect: Some(src_rect),
                        dst,
                        flip_x: false,
                        blend: Blend::Alpha(170),
                    });
                }
            }
        }
    }
    sprites
}

struct SubjectHooks<'a> {
    project: &'a Project,
    source: &'a AppBitmapSource,
    outfit: &'a OutfitSettings,
    subject: &'a ClientSubject,
    clock: Clock,
    tile: (i32, i32),
    layer_index: Option<usize>,
    cells: Vec<(i32, i32)>,
    subject_slot: Option<(usize, usize)>,
}

impl<'a> SubjectHooks<'a> {
    fn new(
        project: &'a Project,
        source: &'a AppBitmapSource,
        outfit: &'a OutfitSettings,
        subject: &'a ClientSubject,
        clock: Clock,
        tile: (i32, i32),
        chosen_layer: Option<&str>,
    ) -> Self {
        let (layer_index, cells) = match subject {
            ClientSubject::MapGraphic { file, .. } => {
                match resolved_layer(project, file, chosen_layer) {
                    Some((index, layer)) => (Some(index), map_graphic_cells(layer, tile)),
                    None => (None, Vec::new()),
                }
            }
            _ => (None, Vec::new()),
        };
        Self {
            project,
            source,
            outfit,
            subject,
            clock,
            tile,
            layer_index,
            cells,
            subject_slot: None,
        }
    }

    fn push_subject(&mut self, anchor: (i32, i32), scene: &mut Scene) {
        let start = scene.sprites.len();
        let sprites = subject_sprites_at(
            self.project,
            self.source,
            self.outfit,
            self.subject,
            anchor,
            self.clock,
        );
        scene.sprites.extend(sprites);
        self.subject_slot = Some((start, scene.sprites.len() - start));
    }
}

impl MapHooks for SubjectHooks<'_> {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile == self.tile && matches!(self.subject, ClientSubject::GroundItem { .. }) {
            self.push_subject(anchor, scene);
        }
    }

    fn players(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile == self.tile
            && matches!(
                self.subject,
                ClientSubject::Paperdoll { .. }
                    | ClientSubject::Body { .. }
                    | ClientSubject::Effect { .. }
                    | ClientSubject::Pose { .. }
                    | ClientSubject::Labels { .. }
                    | ClientSubject::GoldPiles { .. }
            )
        {
            self.push_subject(anchor, scene);
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile == self.tile && matches!(self.subject, ClientSubject::Npc { .. }) {
            self.push_subject(anchor, scene);
        }
    }

    fn has_player_at(&self, tile: (i32, i32)) -> bool {
        tile == self.tile
            && matches!(
                self.subject,
                ClientSubject::Paperdoll { .. }
                    | ClientSubject::Body { .. }
                    | ClientSubject::Effect { .. }
                    | ClientSubject::Pose { .. }
                    | ClientSubject::Labels { .. }
                    | ClientSubject::GoldPiles { .. }
            )
    }

    fn cell_override(
        &mut self,
        layer_index: usize,
        layer: &GraphicLayerDef,
        tile: (i32, i32),
        origin: (i32, i32),
        scene: &mut Scene,
    ) -> bool {
        if self.layer_index != Some(layer_index) || !self.cells.contains(&tile) {
            return false;
        }
        let ClientSubject::MapGraphic {
            file,
            resource,
            src_rect,
        } = self.subject
        else {
            return false;
        };
        push_map_graphic_sprite(
            self.source,
            file,
            *resource,
            *src_rect,
            layer,
            origin,
            scene,
        )
    }
}

/// Builds the focusable client view viewport inside `parent` and forwards its
/// events to `callback`.
pub fn build_viewport<M: 'static + Send>(
    ui: &mut Ui<M>,
    parent: Handle<Panel>,
    source: AppBitmapSource,
    callback: Arc<dyn Fn(ClientViewEvent) -> M>,
) -> Handle<Viewport<M, SceneViewport>> {
    let mouse = callback.clone();
    let keys = callback.clone();
    let resize = callback.clone();
    let frame = callback;
    ui.add(
        parent,
        Viewport::new(SceneViewport::new(source))
            .focusable(true)
            .with_accessible_name("Client View")
            .bounds(0, 0, 320, 300)
            .on_mouse(move |event| Some(mouse(ClientViewEvent::Mouse(event))))
            .on_key(move |event| Some(keys(ClientViewEvent::Key(event.clone()))))
            .on_resize(move |size| {
                resize(ClientViewEvent::Resize {
                    width: size.width,
                    height: size.height,
                })
            })
            .on_frame(move |since| frame(ClientViewEvent::Frame { since })),
    )
}

/// The project outfit, or a dressed outfit picked from the project when none
/// is set (point 3: the Character Poses Client View is never a naked figure).
fn dressed_outfit(project: &Project, outfit: &OutfitSettings) -> OutfitSettings {
    if outfit.armor.is_some()
        || outfit.hat.is_some()
        || outfit.boots.is_some()
        || outfit.weapon.is_some()
        || outfit.shield.is_some()
    {
        return outfit.clone();
    }
    let mut chosen = outfit.clone();
    let Some(items) = project.tables.get("items") else {
        return chosen;
    };
    for (key, record) in items {
        let Some(kind) = project.item_paperdoll(record) else {
            continue;
        };
        let Some(slot) = crate::outfit::OutfitSlot::from_equip_slot(
            eostudio_render::EquipSlot::from_sheet_kind(kind)
                .unwrap_or(eostudio_render::EquipSlot::Armor),
        ) else {
            continue;
        };
        if kind != slot.sheet_kind() || chosen.key(slot).is_some() {
            continue;
        }
        if project
            .item_doll_graphic(record)
            .is_some_and(|value| value > 0)
        {
            chosen.set(slot, Some(key.clone()));
        }
    }
    chosen.hair_style = chosen.hair_style.max(1);
    chosen
}

/// Shared Client View toolbar handles.
#[derive(Debug)]
pub struct ClientToolbar<M: 'static + Send + Clone> {
    pub bar: Handle<Panel>,
    pub zoom_out: Handle<Button<M>>,
    pub zoom: Handle<Button<M>>,
    pub zoom_in: Handle<Button<M>>,
    pub fit: Handle<Button<M>>,
    pub grid: Handle<Button<M>>,
    pub play: Handle<Button<M>>,
    pub directions: [Handle<Button<M>>; 4],
    pub place: Handle<Button<M>>,
    pub random: Handle<Button<M>>,
    pub layer: Handle<Button<M>>,
    pub edit_offsets: Option<Handle<Button<M>>>,
}

/// Rebuilds a Client View toolbar's icons after a light/dark icon change.
pub fn refresh_toolbar_theme<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    toolbar: &ClientToolbar<M>,
) {
    use eostudio::icons::{Icon, image};
    ui[toolbar.zoom_out].set_image(Some(image(Icon::ZoomOut)));
    ui[toolbar.zoom_in].set_image(Some(image(Icon::ZoomIn)));
    ui[toolbar.fit].set_image(Some(image(Icon::Fit)));
    ui[toolbar.grid].set_image(Some(image(Icon::Grid)));
    ui[toolbar.play].set_image(Some(image(Icon::Animate)));
    ui[toolbar.place].set_image(Some(image(Icon::Maps)));
    ui[toolbar.layer].set_image(Some(image(Icon::Overlays)));
    for (button, glyph) in toolbar.directions.iter().zip([
        crate::gfx_paint_doc::ClientGlyph::Down,
        crate::gfx_paint_doc::ClientGlyph::Left,
        crate::gfx_paint_doc::ClientGlyph::Up,
        crate::gfx_paint_doc::ClientGlyph::Right,
    ]) {
        ui[*button].set_image(Some(crate::gfx_paint_doc::client_glyph_image(glyph)));
    }
    ui[toolbar.random].set_image(Some(crate::gfx_paint_doc::client_glyph_image(
        crate::gfx_paint_doc::ClientGlyph::Dice,
    )));
    if let Some(edit_offsets) = toolbar.edit_offsets {
        ui[edit_offsets].set_image(Some(crate::gfx_paint_doc::client_glyph_image(
            crate::gfx_paint_doc::ClientGlyph::EditOffsets,
        )));
    }
}

/// Height of the one-row Client View toolbar.
pub const CLIENT_TOOLBAR_HEIGHT: i32 = 24;

/// Builds the one-row Client View toolbar inside `parent`.
pub fn build_toolbar<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    parent: Handle<Panel>,
    action: Arc<dyn Fn(client_view_action::ClientViewAction) -> M>,
    edit_toggle: Option<Arc<dyn Fn(bool) -> M>>,
) -> ClientToolbar<M> {
    let bar = ui.add(
        parent,
        Panel::new()
            .bevel_outer(bevel::Bevel::None)
            .bounds(0, 0, 320, CLIENT_TOOLBAR_HEIGHT),
    );
    let zoom_out = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomOut))
            .with_accessible_name("Client Zoom Out")
            .with_hint("Zoom out")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::ZoomOut)),
    );
    let zoom = ui.add(
        bar,
        Button::new("200%")
            .with_accessible_name("Client View Zoom")
            .with_hint("Reset the Client View zoom to 100%")
            .bounds(0, 1, 30, 22)
            .on_click(action(client_view_action::ClientViewAction::ResetZoom)),
    );
    let zoom_in = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomIn))
            .with_accessible_name("Client Zoom In")
            .with_hint("Zoom in")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::ZoomIn)),
    );
    let fit = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Fit))
            .with_accessible_name("Client Fit")
            .with_hint("Fit the sample in the Client View")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::Fit)),
    );
    let grid = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Grid))
            .toggle(true)
            .checked(false)
            .with_accessible_name("Client Grid")
            .with_hint("Show or hide the tile grid")
            .bounds(0, 1, 18, 22)
            .on_toggle({
                let action = action.clone();
                move |checked| action(client_view_action::ClientViewAction::Grid(checked))
            }),
    );
    let play = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Animate))
            .toggle(true)
            .checked(false)
            .with_accessible_name("Client Play")
            .with_hint("Play or pause animations")
            .bounds(0, 1, 18, 22)
            .on_toggle({
                let action = action.clone();
                move |checked| action(client_view_action::ClientViewAction::Play(checked))
            }),
    );
    let mut direction_vec = Vec::with_capacity(4);
    for direction in Direction::ALL {
        use crate::gfx_paint_doc::ClientGlyph;
        let (name, glyph, hint) = match direction {
            Direction::Down => ("Down", ClientGlyph::Down, "Face down"),
            Direction::Left => ("Left", ClientGlyph::Left, "Face left"),
            Direction::Up => ("Up", ClientGlyph::Up, "Face up"),
            Direction::Right => ("Right", ClientGlyph::Right, "Face right"),
        };
        let action = action.clone();
        let handle = ui.add(
            bar,
            Button::new("")
                .image(crate::gfx_paint_doc::client_glyph_image(glyph))
                .toggle(true)
                .checked(direction == Direction::Down)
                .with_accessible_name(format!("Client Direction {name}"))
                .with_hint(hint)
                .bounds(0, 1, 18, 22)
                .on_toggle(move |_| {
                    action(client_view_action::ClientViewAction::Direction(direction))
                }),
        );
        direction_vec.push(handle);
    }
    let directions: [Handle<Button<M>>; 4] = direction_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("four Client View direction buttons"));
    let place = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Maps))
            .with_accessible_name("Map and Coordinates")
            .with_hint("Choose the sample map and tile")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::PickPlace)),
    );
    let random = ui.add(
        bar,
        Button::new("")
            .image(crate::gfx_paint_doc::client_glyph_image(
                crate::gfx_paint_doc::ClientGlyph::Dice,
            ))
            .with_accessible_name("Random Place")
            .with_hint("Move the sample to a random map tile")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::RandomPlace)),
    );
    let layer = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Overlays))
            .visible(false)
            .with_accessible_name("Map Layer")
            .with_hint("Map layer: Ground")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::NextLayer)),
    );
    let edit_offsets = edit_toggle.map(|toggle| {
        ui.add(
            bar,
            Button::new("")
                .image(crate::gfx_paint_doc::client_glyph_image(
                    crate::gfx_paint_doc::ClientGlyph::EditOffsets,
                ))
                .toggle(true)
                .checked(false)
                .with_accessible_name("Edit Offsets")
                .with_hint("Edit Offsets: drag drawing offsets in the view")
                .bounds(0, 1, 18, 22)
                .on_toggle(move |checked| toggle(checked)),
        )
    });
    ClientToolbar {
        bar,
        zoom_out,
        zoom,
        zoom_in,
        fit,
        grid,
        play,
        directions,
        place,
        random,
        layer,
        edit_offsets,
    }
}

#[cfg(test)]
thread_local! {
    static TOOLBAR_LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_toolbar_layout_count() {
    TOOLBAR_LAYOUTS.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn toolbar_layout_count() -> usize {
    TOOLBAR_LAYOUTS.with(|count| count.get())
}

/// Lays out the toolbar controls in one row starting at the left of `(x, y)`.
/// An optional place caption on the map button widens it when there is room;
/// otherwise only the map icon remains.
pub fn layout_toolbar<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    toolbar: &ClientToolbar<M>,
    x: i32,
    y: i32,
    width: i32,
    layer_available: bool,
) {
    #[cfg(test)]
    TOOLBAR_LAYOUTS.with(|count| count.set(count.get() + 1));
    let width = width.max(1);
    ui[toolbar.bar].set_bounds(x, y, width, CLIENT_TOOLBAR_HEIGHT);
    let layer_w = if layer_available { 16 } else { 0 };
    let icon_count = 11 + i32::from(toolbar.edit_offsets.is_some());
    let available = (width - layer_w).max(1);
    let default_icon_w = ((available - 32) / icon_count).clamp(14, 18);
    let default_zoom_w = (available - default_icon_w * icon_count).clamp(32, 42);
    let caption = ui[toolbar.place].caption().to_owned();
    let text_w = if caption.is_empty() {
        0
    } else {
        ui.text_size(&caption, false).width
    };
    let mut icon_w = default_icon_w;
    let mut zoom_w = default_zoom_w;
    let mut place_w = default_icon_w;
    let mut shown = String::new();
    if text_w > 0 {
        let candidates = [default_icon_w, 16.clamp(14, default_icon_w), 14];
        for candidate_icon in candidates {
            if candidate_icon > default_icon_w || candidate_icon < 14 {
                continue;
            }
            let candidate_place = (16 + 4 + text_w + 4).max(candidate_icon);
            let spare = width - layer_w - candidate_icon * icon_count - zoom_w;
            if candidate_place - candidate_icon <= spare {
                icon_w = candidate_icon;
                place_w = candidate_place;
                shown = caption.clone();
                break;
            }
            let min_zoom = 32;
            let spare = width - layer_w - candidate_icon * icon_count - min_zoom;
            if candidate_place - candidate_icon <= spare {
                icon_w = candidate_icon;
                zoom_w = min_zoom;
                place_w = candidate_place;
                shown = caption.clone();
                break;
            }
        }
    }
    if ui[toolbar.place].caption() != shown {
        ui[toolbar.place].set_caption(shown);
    }
    let mut cursor = 0;
    let mut place = |ui: &mut Ui<M>, handle: Handle<Button<M>>, w: i32| {
        ui[handle].set_bounds(cursor, 1, w, CLIENT_TOOLBAR_HEIGHT - 2);
        cursor += w;
    };
    place(ui, toolbar.zoom_out, icon_w);
    place(ui, toolbar.zoom, zoom_w);
    place(ui, toolbar.zoom_in, icon_w);
    place(ui, toolbar.fit, icon_w);
    place(ui, toolbar.grid, icon_w);
    place(ui, toolbar.play, icon_w);
    for handle in toolbar.directions {
        place(ui, handle, icon_w);
    }
    place(ui, toolbar.place, place_w);
    place(ui, toolbar.random, icon_w);
    ui[toolbar.layer].set_visible(layer_available);
    if layer_available {
        place(ui, toolbar.layer, layer_w);
    } else {
        ui[toolbar.layer].set_bounds(0, 1, 0, 0);
    }
    if let Some(edit) = toolbar.edit_offsets {
        place(ui, edit, icon_w);
        ui[edit].set_visible(true);
    }
}

/// Pushes the Client View state into the toolbar widgets.
pub fn sync_toolbar<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    toolbar: &ClientToolbar<M>,
    view: &ClientView,
) {
    let zoom_text = format!("{}%", view.zoom);
    if ui[toolbar.zoom].caption() != zoom_text {
        ui[toolbar.zoom].set_caption(zoom_text);
    }
    if ui[toolbar.grid].is_checked() != view.grid {
        ui[toolbar.grid].set_checked(view.grid);
    }
    if ui[toolbar.play].is_checked() != view.playing {
        ui[toolbar.play].set_checked(view.playing);
    }
    let direction = view.direction_override.unwrap_or(view.direction);
    for (index, item) in Direction::ALL.iter().enumerate() {
        let checked = *item == direction;
        if ui[toolbar.directions[index]].is_checked() != checked {
            ui[toolbar.directions[index]].set_checked(checked);
        }
    }
}

/// Applies a Client View render update to a viewport.
pub fn apply_client_update<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    viewport: Handle<Viewport<M, SceneViewport>>,
    update: ClientUpdate,
) {
    let renderer = ui[viewport].renderer_mut();
    if let Some((scene, camera)) = update.full {
        renderer.set_scene(scene, camera);
    }
    if let Some(replace) = update.replace {
        renderer.edit_scene(|scene| {
            let end = (replace.start + replace.old_count).min(scene.sprites.len());
            let start = replace.start.min(end);
            scene.sprites.splice(start..end, replace.sprites);
        });
    }
    if let Some(lines) = update.lines {
        renderer.edit_scene(|scene| {
            scene.lines = lines;
        });
    }
    for bitmap in update.invalidate {
        renderer.invalidate_bitmap(bitmap);
    }
}

/// Alias module so the toolbar builder can name the action type without
/// clashing with its `action` closure parameter.
mod client_view_action {
    pub use crate::msg::ClientViewAction;
}

/// User-facing status line for an offset drag: `Fox: X 3, Y -16`.
pub fn offset_status(hit: &OffsetHit) -> String {
    let primary = hit.fields.first();
    let has_x = primary.is_some_and(|pair| pair.x_field.is_some());
    let has_y = primary.is_some_and(|pair| pair.y_field.is_some());
    match (has_x, has_y) {
        (true, true) => format!("{}: X {}, Y {}", hit.label, hit.value.0, hit.value.1),
        (true, false) => format!("{}: X {}", hit.label, hit.value.0),
        (false, true) => format!("{}: Y {}", hit.label, hit.value.1),
        (false, false) => hit.label.clone(),
    }
}

impl crate::app::App {
    fn client_doc_index(&self, doc: &crate::documents::DocKey) -> Option<usize> {
        self.documents
            .iter()
            .position(|document| &document.key == doc)
    }

    /// Applies one direct offset-drag outcome as coalesced undo steps.
    pub(crate) fn apply_client_edit_outcome(
        &mut self,
        ui: &mut bevel::Ui<crate::msg::Msg>,
        doc: &crate::documents::DocKey,
        outcome: Option<ClientEditOutcome>,
    ) -> bool {
        let Some(outcome) = outcome else {
            return false;
        };
        match outcome {
            ClientEditOutcome::DragStart(hit) => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return false;
                };
                if let Some(index) = self.client_doc_index(doc)
                    && let Some(document) = self.documents.get_mut(index)
                {
                    document.client_drag_before = Some(project.client_tables.clone());
                    document.last_client_tables_field = None;
                    document.undo.seal();
                }
                crate::shell::status::set_message(ui, self.status, offset_status(&hit));
                false
            }
            ClientEditOutcome::DragMove { hit, screen_delta } => {
                let Some(index) = self.client_doc_index(doc) else {
                    return false;
                };
                let Some(before) = self.documents[index].client_drag_before.clone() else {
                    return false;
                };
                let Some(current) = self
                    .open
                    .as_ref()
                    .map(|open| open.project.client_tables.clone())
                else {
                    return false;
                };
                let mut after = before.clone();
                for pair in &hit.fields {
                    if let Some(field) = &pair.x_field
                        && pair.x_sign != 0
                        && let Some(old) = before
                            .field_value(hit.group, &hit.key, field)
                            .and_then(|value| value.as_i64())
                    {
                        let value = old.saturating_add(
                            i64::from(screen_delta.0).saturating_mul(i64::from(pair.x_sign)),
                        );
                        after.set_field(
                            hit.group,
                            &hit.key,
                            field,
                            eostudio_core::client_tables::FieldValue::Int(value),
                        );
                    }
                    if let Some(field) = &pair.y_field
                        && pair.y_sign != 0
                        && let Some(old) = before
                            .field_value(hit.group, &hit.key, field)
                            .and_then(|value| value.as_i64())
                    {
                        let value = old.saturating_add(
                            i64::from(screen_delta.1).saturating_mul(i64::from(pair.y_sign)),
                        );
                        after.set_field(
                            hit.group,
                            &hit.key,
                            field,
                            eostudio_core::client_tables::FieldValue::Int(value),
                        );
                    }
                }
                if after != current {
                    let command = eostudio_core::edit::Command::SetClientTables {
                        before: current,
                        after: after.clone(),
                    };
                    let applied = self.edit_project(|project, _refs| {
                        project.set_client_tables(after);
                    });
                    if applied.is_none() {
                        return false;
                    }
                    if let Some(document) = self.documents.get_mut(index) {
                        document.undo.push(command, true);
                        document.dirty = !document.undo.is_clean_at(document.save_point);
                        let (panel, dirty) = (document.panel, document.dirty);
                        ui.set_dirty(panel, dirty);
                    }
                    self.refresh_client_tables_active_doc(ui, doc);
                }
                crate::shell::status::set_message(ui, self.status, offset_status(&hit));
                true
            }
            ClientEditOutcome::DragEnd { hit, committed } => {
                if let Some(index) = self.client_doc_index(doc) {
                    self.documents[index].client_drag_before = None;
                    self.documents[index].last_client_tables_field = None;
                    if committed {
                        self.documents[index].undo.seal();
                    }
                }
                if committed {
                    crate::shell::status::set_message(ui, self.status, offset_status(&hit));
                    self.refresh_commands(ui);
                    self.sync_caption(ui);
                }
                true
            }
            ClientEditOutcome::DragCancel(hit) => {
                if let Some(index) = self.client_doc_index(doc) {
                    let had_edit = self.documents[index].client_drag_before.is_some()
                        && self.documents[index].undo.undo_command().is_some();
                    self.documents[index].client_drag_before = None;
                    self.documents[index].last_client_tables_field = None;
                    if had_edit {
                        self.undo_and_drop_last_document_command(ui, index);
                        self.refresh_client_tables_active_doc(ui, doc);
                    }
                }
                let _ = hit;
                crate::shell::status::set_message(ui, self.status, "Offset change canceled");
                true
            }
        }
    }

    /// Updates the bitmap source tables and the active document's fields and
    /// Client View without rebuilding the map scene.
    pub(crate) fn refresh_client_tables_active_doc(
        &mut self,
        ui: &mut bevel::Ui<crate::msg::Msg>,
        doc: &crate::documents::DocKey,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let generation = open.project.client_tables_generation();
        let tables = open.project.client_tables.clone();
        let project = open.project.clone();
        let Some(source) = self.bitmaps.as_ref().cloned() else {
            return;
        };
        source.set_client_tables(&tables);
        self.bitmaps_tables_generation = generation;
        let thumbs = self.ref_ui.service();
        for document in &mut self.documents {
            if &document.key != doc {
                continue;
            }
            if let Some(gfx) = document.gfx.as_mut() {
                crate::gfx_doc::refresh_document(ui, gfx, &project, &source, thumbs);
            } else if let Some(paint) = document.paint.as_mut() {
                crate::gfx_paint_doc::refresh_paint_preview(ui, paint, &project, &source);
            } else if let Some(drawing) = document.client_drawing.as_mut() {
                crate::client_drawing::refresh_document(ui, drawing, &project, &source);
            }
            break;
        }
    }

    /// Resets named fields of one client drawing entry to their defaults.
    pub(crate) fn reset_client_offset(
        &mut self,
        ui: &mut bevel::Ui<crate::msg::Msg>,
        doc: &crate::documents::DocKey,
        group: ClientGroup,
        key: &str,
        fields: &[String],
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = open.project.clone();
        let before = project.client_tables.clone();
        let mut after = before.clone();
        let mut changed = false;
        for field in fields {
            changed |= after.reset_field(group, key, field);
        }
        if !changed {
            return;
        }
        if let Some(index) = self.client_doc_index(doc) {
            self.documents[index].last_client_tables_field = None;
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, false) {
            crate::shell::status::set_message(ui, self.status, error);
            return;
        }
        self.refresh_after_client_tables_edit(ui);
    }
}

impl crate::app::App {
    /// Handles a Client View mouse event in a graphics library document,
    /// including direct offset dragging.
    pub(crate) fn handle_gfx_client_mouse(
        &mut self,
        ui: &mut bevel::Ui<crate::msg::Msg>,
        doc: &crate::documents::DocKey,
        event: &MouseEvent,
    ) -> bool {
        let Some(index) = self.client_doc_index(doc) else {
            return false;
        };
        let (Some(project), Some(source)) = (
            self.open.as_ref().map(|open| open.project.clone()),
            self.bitmaps.as_ref().cloned(),
        ) else {
            return false;
        };
        let Some(subject) = self
            .documents
            .get(index)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| {
                let tables = source.client_tables();
                crate::gfx_doc::client_subject_for(gfx, &tables)
            })
        else {
            return false;
        };
        let outfit = source.project_outfit();
        let outcome = {
            let Some(gfx) = self.documents[index].gfx.as_mut() else {
                return false;
            };
            gfx.client_state
                .handle_mouse_with(&project, &source, &subject, &outfit, true, event)
        };
        let viewport = self.documents[index].gfx.as_ref().map(|gfx| gfx.preview);
        if let Some(viewport) = viewport {
            let cursor = self.documents[index]
                .gfx
                .as_ref()
                .map(|gfx| gfx.client_state.edit_cursor())
                .unwrap_or(bevel::Cursor::Arrow);
            ui[viewport].set_cursor(cursor);
        }
        let edit_move = matches!(outcome.edit, Some(ClientEditOutcome::DragMove { .. }));
        if let Some(edit) = outcome.edit.clone() {
            // Do not hold an Arc clone while the edit mutates the project in place.
            drop(subject);
            drop(outcome);
            drop(project);
            drop(source);
            self.apply_client_edit_outcome(ui, doc, Some(edit));
            if !edit_move {
                let (Some(project), Some(source)) = (
                    self.open.as_ref().map(|open| open.project.clone()),
                    self.bitmaps.as_ref().cloned(),
                ) else {
                    return true;
                };
                let thumbs = self.ref_ui.service();
                if let Some(gfx) = self
                    .documents
                    .get_mut(index)
                    .and_then(|document| document.gfx.as_mut())
                {
                    crate::gfx_doc::refresh_document(ui, gfx, &project, &source, thumbs);
                }
            }
        } else if outcome.changed {
            let thumbs = self.ref_ui.service();
            if let Some(gfx) = self
                .documents
                .get_mut(index)
                .and_then(|document| document.gfx.as_mut())
            {
                crate::gfx_doc::refresh_document(ui, gfx, &project, &source, thumbs);
            }
        }
        true
    }

    /// Cancels an offset drag with Esc in a graphics document, returning
    /// whether the key was used.
    pub(crate) fn handle_gfx_client_key(
        &mut self,
        ui: &mut bevel::Ui<crate::msg::Msg>,
        doc: &crate::documents::DocKey,
        event: &KeyEvent,
    ) -> bool {
        let Some(index) = self.client_doc_index(doc) else {
            return false;
        };
        let Some(edit) = self
            .documents
            .get_mut(index)
            .and_then(|document| document.gfx.as_mut())
            .and_then(|gfx| gfx.client_state.cancel_edit_key(event))
        else {
            return false;
        };
        self.apply_client_edit_outcome(ui, doc, Some(edit));
        let (Some(project), Some(source)) = (
            self.open.as_ref().map(|open| open.project.clone()),
            self.bitmaps.as_ref().cloned(),
        ) else {
            return true;
        };
        let thumbs = self.ref_ui.service();
        if let Some(gfx) = self
            .documents
            .get_mut(index)
            .and_then(|document| document.gfx.as_mut())
        {
            crate::gfx_doc::refresh_document(ui, gfx, &project, &source, thumbs);
        }
        true
    }
}

/// Opens the "Reset to Client Default" context menu when `point` (form
/// client coordinates) lies over an editable Client View offset.
pub(crate) fn client_offset_context_menu(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    point: bevel::Point,
) -> bool {
    let Some(origin) = ui.form_client_origin(app.form) else {
        return false;
    };
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let Some(source) = app.bitmaps.as_ref().cloned() else {
        return false;
    };
    let project = open.project.clone();
    let tables = source.client_tables();
    let outfit = source.project_outfit();
    for document in &app.documents {
        enum View<'a> {
            Gfx(&'a crate::gfx_doc::GfxDocument),
            Paint(&'a crate::gfx_paint_doc::GfxPaintDocument),
            Drawing(&'a crate::client_drawing::ClientDrawingDoc),
        }
        let (rect, view, editing) = if let Some(gfx) = document.gfx.as_ref() {
            (ui.widget_rect(gfx.preview), View::Gfx(gfx), true)
        } else if let Some(paint) = document.paint.as_ref() {
            (
                ui.widget_rect(paint.client_view),
                View::Paint(paint),
                paint.edit_offsets && paint.client_view_visible,
            )
        } else {
            continue;
        };
        if !editing {
            continue;
        }
        let Some(rect) = rect else { continue };
        let rect = rect.translate(bevel::Point::new(-origin.x, -origin.y));
        if !rect.contains(point) {
            continue;
        }
        let local = (point.x - rect.x, point.y - rect.y);
        let (state, subject) = match view {
            View::Gfx(gfx) => {
                let subject = crate::gfx_doc::client_subject_for(gfx, &tables);
                (&gfx.client_state, subject)
            }
            View::Paint(paint) => {
                let subject = crate::gfx_paint_doc::client_subject(paint, &project);
                (&paint.client_state, subject)
            }
            View::Drawing(drawing) => {
                let subject = crate::client_drawing::client_subject_for(drawing, &project, &source);
                (&drawing.client_state, subject)
            }
        };
        let Some(subject) = subject else { continue };
        let Some(hit) = state.offset_hit(&project, &source, &subject, &outfit, local, false) else {
            continue;
        };
        let mut fields = Vec::new();
        for pair in &hit.fields {
            if let Some(field) = &pair.x_field
                && !fields.contains(field)
            {
                fields.push(field.clone());
            }
            if let Some(field) = &pair.y_field
                && !fields.contains(field)
            {
                fields.push(field.clone());
            }
        }
        if fields.is_empty() {
            continue;
        }
        let changed = hit.value != hit.default_value;
        let doc = document.key.clone();
        let group = hit.group;
        let key = hit.key.clone();
        let item = bevel::MenuItem::new("Reset to Client Default")
            .enabled(changed)
            .on_click(crate::msg::Msg::ClientDrawing(
                crate::msg::ClientDrawingMsg::ResetOffset {
                    doc,
                    group,
                    key,
                    fields,
                },
            ));
        let menu = bevel::Menu::new().item(item);
        ui.popup_menu(app.form, menu, point);
        return true;
    }
    false
}
