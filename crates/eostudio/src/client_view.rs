#![allow(dead_code)] // r7-paint: the client view grows over points 6-8.

//! Live client view shared by Paint and later offset editing.
//!
//! The module knows nothing about Paint documents: callers hand it what to
//! show (graphic kind, id, frame/action/direction and an optional picture
//! override for the frame being painted) and a sample place, and it builds the
//! real map scene with the same renderer as the map editor.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevel::{
    Button, Handle, KeyEvent, MouseButton, MouseEvent, MouseKind, Panel, ScrollZoom,
    ScrollZoomAction, Ui, Viewport,
};
use eostudio_core::client_tables::{PoseAction, PoseGender, PoseSide};
use eostudio_core::gfx_lib::{self, SheetKind};
use eostudio_core::keys::Key;
use eostudio_core::map_model::map_tile_size;
use eostudio_core::project::Project;
use eostudio_core::schema::{Anchor, DrawPass, GraphicLayerDef};
use eostudio_render::effects::swing_effect_sprites;
use eostudio_render::effects::{
    EffectAnchor, EffectLayer, effect_sprites_with_clock, ground_item_sprites,
};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{MapHooks, MapRenderOptions, MapSceneCache};
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock, Direction,
    DollGraphic, EquipSlot, Equipment, Gender, IRect, Line, NpcAction, Scene, Sprite,
    character_sprites, npc_sprites,
};
use serde::{Deserialize, Serialize};

use crate::bitmap_source::AppBitmapSource;
use crate::iso_stage;
use crate::map_doc;
use crate::outfit::OutfitSettings;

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
        gender: Gender,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
    },
    /// A character-body sheet frame (`gfx008`) on a fitting character.
    Body {
        skin: u32,
        gender: Gender,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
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
    },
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
            | ClientSubject::Pose { .. } => Self::Character,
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

/// Hover and drag state for direct offset editing (filled in point 2).
#[derive(Debug, Clone, Default)]
struct ClientOffsetEdit {
    hovered: Option<OffsetHit>,
    drag: Option<OffsetDragState>,
}

/// One editable place in the Client View.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetHit {
    pub group: eostudio_core::client_tables::ClientGroup,
    pub key: String,
    pub fields: Vec<String>,
    pub label: String,
    pub rect: (i32, i32, i32, i32),
    pub value: (i32, i32),
    pub default_value: (i32, i32),
    pub x_sign: i32,
    pub y_sign: i32,
}

#[derive(Debug, Clone)]
struct OffsetDragState {
    hit: OffsetHit,
    start: (i32, i32),
    applied: (i32, i32),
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
        default_place(project)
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
        let place = random_place(project, current.as_ref(), self.random_seed)?;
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

    /// Handles one pointer event on the Client View viewport.
    pub fn handle_mouse(&mut self, project: &Project, event: &MouseEvent) -> ClientMouseOutcome {
        let mut outcome = ClientMouseOutcome::default();
        let point = (event.position.x, event.position.y);
        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                if let Some(place) = self.place_at_point(project, point) {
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
            MouseKind::Up(_) => {
                self.drag = None;
            }
            MouseKind::Move => {
                if let Some(drag) = self.drag
                    && (event.buttons.middle || event.buttons.right)
                {
                    let dx = point.0.saturating_sub(drag.start.0);
                    let dy = point.1.saturating_sub(drag.start.1);
                    let camera = map_doc::pan_camera_for_drag(drag.camera, drag.zoom, dx, dy);
                    if Some(camera) != self.resolved_camera(project) {
                        self.camera = Some(camera);
                        outcome.changed = true;
                    }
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
                }
            }
            _ => {}
        }
        outcome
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
                full: Some((built.scene, built.camera)),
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
        ClientUpdate {
            full: None,
            replace,
            invalidate,
            lines: None,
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
        let _ = schema;
        let options = MapRenderOptions {
            center: Some((0, 0)),
            animate: self.playing,
            show_editor_overlays: false,
            show_specs: false,
            show_iso_grid: self.grid,
            show_npcs: true,
            show_items: true,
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
            options.show_npcs,
            options.show_items,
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

/// Deterministic seeded random sample place. Chooses a valid tile on any
/// project map, rerolling instead of repeating `current` when another place
/// exists.
pub fn random_place(
    project: &Project,
    current: Option<&ClientPlace>,
    seed: u64,
) -> Option<ClientPlace> {
    let schema = project.map_schema()?;
    let maps: Vec<(&Key, (i32, i32))> = project
        .map_documents
        .iter()
        .filter_map(|(key, map)| {
            let (width, height) = map_tile_size(map, schema);
            (width > 0 && height > 0).then_some((key, (width, height)))
        })
        .collect();
    if maps.is_empty() {
        return None;
    }
    let mut rng = SplitMix64(seed ^ 0xa076_1d64_78bd_642f);
    let mut candidate = None;
    for _ in 0..32 {
        let (key, (width, height)) = maps[(rng.next() % maps.len() as u64) as usize];
        let x = (rng.next() % u64::from(width as u32)) as i32;
        let y = (rng.next() % u64::from(height as u32)) as i32;
        let place = ClientPlace {
            map: key.clone(),
            x,
            y,
        };
        let repeats = current.is_some_and(|old| old == &place);
        candidate = Some(place);
        if !repeats {
            break;
        }
    }
    candidate
}

/// Default sample place: the middle of the first real map in the project.
pub fn default_place(project: &Project) -> Option<ClientPlace> {
    let schema = project.map_schema()?;
    let (key, map) = project.map_documents.iter().next()?;
    let (width, height) = map_tile_size(map, schema);
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(ClientPlace {
        map: key.clone(),
        x: width / 2,
        y: height / 2,
    })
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
            gender,
            ..
        } => {
            let mut appearance = outfit.appearance(*gender);
            appearance.gender = *gender;
            appearance.skin = clamp_skin(appearance.skin);
            let own_doll = match kind {
                SheetKind::Hair => {
                    appearance.hair_style = i64::from(*value);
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
            Some((appearance, outfit.equipment(project, own_doll)))
        }
        ClientSubject::Body { skin, gender, .. } => {
            let mut appearance = outfit.appearance(*gender);
            appearance.gender = *gender;
            appearance.skin = clamp_skin(i64::from(*skin));
            Some((appearance, outfit.equipment(project, None)))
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
        ClientSubject::MapGraphic { .. } | ClientSubject::Picture { .. } => Vec::new(),
    }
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
            .accessible_name("Client View")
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
            .accessible_name("Client Zoom Out")
            .hint("Zoom out")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::ZoomOut)),
    );
    let zoom = ui.add(
        bar,
        Button::new("200%")
            .accessible_name("Client View Zoom")
            .hint("Reset the Client View zoom to 100%")
            .bounds(0, 1, 30, 22)
            .on_click(action(client_view_action::ClientViewAction::ResetZoom)),
    );
    let zoom_in = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomIn))
            .accessible_name("Client Zoom In")
            .hint("Zoom in")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::ZoomIn)),
    );
    let fit = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Fit))
            .accessible_name("Client Fit")
            .hint("Fit the sample in the Client View")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::Fit)),
    );
    let grid = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Grid))
            .toggle(true)
            .checked(false)
            .accessible_name("Client Grid")
            .hint("Show or hide the tile grid")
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
            .accessible_name("Client Play")
            .hint("Play or pause animations")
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
                .accessible_name(format!("Client Direction {name}"))
                .hint(hint)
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
            .accessible_name("Map and Coordinates")
            .hint("Choose the sample map and tile")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::PickPlace)),
    );
    let random = ui.add(
        bar,
        Button::new("")
            .image(crate::gfx_paint_doc::client_glyph_image(
                crate::gfx_paint_doc::ClientGlyph::Dice,
            ))
            .accessible_name("Random Place")
            .hint("Move the sample to a random map tile")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::RandomPlace)),
    );
    let layer = ui.add(
        bar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::Overlays))
            .visible(false)
            .accessible_name("Map Layer")
            .hint("Map layer: Ground")
            .bounds(0, 1, 18, 22)
            .on_click(action(client_view_action::ClientViewAction::NextLayer)),
    );
    let edit_offsets = edit_toggle.map(|toggle| {
        ui.add(
            bar,
            Button::new("Edit Offsets")
                .toggle(true)
                .checked(false)
                .accessible_name("Edit Offsets")
                .hint("Drag drawing offsets in the view")
                .bounds(0, 1, 76, 22)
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

/// Lays out the toolbar controls in one row of `width` pixels at `(x, y)`.
pub fn layout_toolbar<M: 'static + Send + Clone>(
    ui: &mut Ui<M>,
    toolbar: &ClientToolbar<M>,
    x: i32,
    y: i32,
    width: i32,
    layer_available: bool,
) {
    let width = width.max(1);
    ui[toolbar.bar].set_bounds(x, y, width, CLIENT_TOOLBAR_HEIGHT);
    let edit_w = toolbar.edit_offsets.map_or(0, |_| 80);
    let layer_w = if layer_available { 16 } else { 0 };
    let icons = 11;
    let available = (width - layer_w - edit_w - 4).max(icons * 14 + 24);
    let icon_w = ((available - 24) / icons).clamp(14, 18);
    let zoom_w = (available - icon_w * icons).clamp(22, 40);
    let total = icon_w * icons + zoom_w + layer_w + edit_w;
    let mut x = ((width - total) / 2).max(0);
    let mut place = |ui: &mut Ui<M>, handle: Handle<Button<M>>, w: i32| {
        ui[handle].set_bounds(x, 1, w, CLIENT_TOOLBAR_HEIGHT - 2);
        x += w;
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
    place(ui, toolbar.place, icon_w);
    place(ui, toolbar.random, icon_w);
    ui[toolbar.layer].set_visible(layer_available);
    if layer_available {
        place(ui, toolbar.layer, layer_w);
    } else {
        ui[toolbar.layer].set_bounds(0, 1, 0, 0);
    }
    if let Some(edit) = toolbar.edit_offsets {
        ui[edit].set_bounds(x + 4, 1, 76, CLIENT_TOOLBAR_HEIGHT - 2);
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
