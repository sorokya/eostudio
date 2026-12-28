#![allow(dead_code)] // r7-paint: the client view grows over points 6-8.

//! Live client view shared by Paint and later offset editing.
//!
//! The module knows nothing about Paint documents: callers hand it what to
//! show (graphic kind, id, frame/action/direction and an optional picture
//! override for the frame being painted) and a sample place, and it builds the
//! real map scene with the same renderer as the map editor.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevel::{Handle, KeyEvent, MouseEvent, Panel, ScrollZoom, Ui, Viewport};
use eostudio_core::gfx_lib::{self, SheetKind};
use eostudio_core::keys::Key;
use eostudio_core::map_model::map_tile_size;
use eostudio_core::project::Project;
use eostudio_core::schema::{Anchor, DrawPass, GraphicLayerDef};
use eostudio_render::effects::{EffectAnchor, EffectLayer, effect_sprites, ground_item_sprites};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{MapHooks, MapRenderOptions, MapSceneCache};
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock, Direction,
    DollGraphic, EquipSlot, Equipment, Gender, IRect, NpcAction, Scene, Sprite, character_sprites,
    npc_sprites,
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
    /// A spell effect (`gfx024`) on a character.
    Effect { graphic: i64, frame: u32 },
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
            | ClientSubject::Effect { .. } => Self::Character,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SceneKey {
    place: Option<ClientPlace>,
    view_size: (i32, i32),
    camera: Option<(f64, f64)>,
    zoom: u16,
    playing: bool,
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

/// The client view's interactive state, independent of Paint.
#[derive(Debug)]
pub struct ClientView {
    pub zoom: u16,
    pub camera: Option<(f64, f64)>,
    pub view_size: (i32, i32),
    pub grid: bool,
    pub playing: bool,
    pub direction: Direction,
    pub place: Option<ClientPlace>,
    pub layer: Option<String>,
    pub gesture: ScrollZoom,
    pub clock: Clock,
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
            place: None,
            layer: None,
            gesture: ScrollZoom::new().scroll_zooms(true),
            clock: Clock::default(),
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
        }
    }

    /// The remembered place when its map still exists (clamped to that map),
    /// otherwise a sensible default tile on the first real map. `None` only
    /// when the project has no maps to sample.
    pub fn resolved_place(&self, project: &Project) -> Option<ClientPlace> {
        let Some(schema) = project.map_schema() else {
            return None;
        };
        if let Some(place) = &self.place
            && let Some(map) = project.map_documents.get(&place.map)
        {
            let (width, height) = map_tile_size(map, &schema);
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
            layer: self.layer.clone(),
            subject: SceneSubjectKind::of(subject),
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let full_rebuild = !cache.initialized || cache.key.as_ref() != Some(&key);
        if full_rebuild {
            let key_map = place.as_ref().map(|sample| sample.map.clone());
            if cache.map_key != key_map {
                cache.map_cache.invalidate();
                cache.map_key = key_map;
            }
            let built =
                self.build_scene_parts(project, source, subject, outfit, &mut cache.map_cache);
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
                if let Some((start, count)) = cache.subject_slot {
                    if let Some(slice) = cache.scene.sprites.get(start..start + count) {
                        for sprite in slice {
                            if sprite.src.gfx != eostudio_render::CHARACTER_CELL_GFX
                                && !invalidate.contains(&sprite.src)
                            {
                                invalidate.push(sprite.src);
                            }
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
            };
        }
        let mut invalidate = Vec::new();
        let mut replace = None;
        match &key.subject {
            SceneSubjectKind::Character | SceneSubjectKind::Npc | SceneSubjectKind::GroundItem => {
                let new_sprites =
                    subject_sprites_at(project, source, outfit, subject, cache.anchor);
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
        let mut options = MapRenderOptions::default();
        options.center = Some((0, 0));
        options.animate = self.playing;
        options.show_editor_overlays = false;
        options.show_specs = false;
        options.show_iso_grid = false;
        options.show_npcs = true;
        options.show_items = true;
        options.hidden_entity_layers.clear();
        let camera = self
            .camera
            .unwrap_or_else(|| map_doc::camera_for_center(self.view_size, place.tile(), zoom));
        let mut hooks = SubjectHooks::new(
            project,
            source,
            outfit,
            subject,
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
                let sprites = subject_sprites_at(project, source, outfit, subject, anchor);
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

/// Default sample place: the middle of the first real map in the project.
pub fn default_place(project: &Project) -> Option<ClientPlace> {
    let schema = project.map_schema()?;
    let (key, map) = project.map_documents.iter().next()?;
    let (width, height) = map_tile_size(map, &schema);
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
        _ => None,
    }
}

fn subject_sprites_at(
    project: &Project,
    source: &AppBitmapSource,
    outfit: &OutfitSettings,
    subject: &ClientSubject,
    anchor: (i32, i32),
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
        } => match subject_character(project, source, outfit, subject) {
            Some((appearance, equipment)) => character_sprites(
                appearance, equipment, *direction, *action, *frame, anchor, source,
            ),
            None => Vec::new(),
        },
        ClientSubject::GroundItem { graphic } => {
            ground_item_sprites(source, *graphic, 1, false, anchor)
        }
        ClientSubject::Effect { graphic, frame } => {
            let Some((appearance, equipment)) = subject_character(project, source, outfit, subject)
            else {
                return Vec::new();
            };
            let mut sprites = effect_sprites(
                *graphic,
                *frame,
                EffectAnchor::Actor(anchor),
                EffectLayer::Behind,
                source,
            );
            sprites.extend(character_sprites(
                appearance,
                equipment,
                Direction::Down,
                CharacterAction::Stand,
                0,
                anchor,
                source,
            ));
            for layer in [EffectLayer::Blend, EffectLayer::Front] {
                sprites.extend(effect_sprites(
                    *graphic,
                    *frame,
                    EffectAnchor::Actor(anchor),
                    layer,
                    source,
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
            tile,
            layer_index,
            cells,
            subject_slot: None,
        }
    }

    fn push_subject(&mut self, anchor: (i32, i32), scene: &mut Scene) {
        let start = scene.sprites.len();
        let sprites =
            subject_sprites_at(self.project, self.source, self.outfit, self.subject, anchor);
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
