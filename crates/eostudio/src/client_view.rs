#![allow(dead_code)] // r7-paint: the client view grows over points 6-8.

//! Live client view shared by Paint and later offset editing.
//!
//! The module knows nothing about Paint documents: callers hand it what to
//! show (graphic kind, id, frame/action/direction and an optional picture
//! override for the frame being painted) and a sample place, and it builds the
//! real map scene with the same renderer as the map editor.

use std::sync::Arc;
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

/// The client view's interactive state, independent of Paint.
#[derive(Debug, Clone)]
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

    /// Builds the Client View scene for `subject`.
    pub fn build_scene(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
    ) -> ClientScene {
        if let ClientSubject::Picture {
            file,
            resource,
            src_rect,
        } = subject
        {
            return picture_scene(source, file, *resource, *src_rect);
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
        let mut cache = MapSceneCache::new();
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
            &mut cache,
            &mut hooks,
        );
        let _ = schema;
        ClientScene {
            scene,
            camera,
            place: Some(place),
        }
    }

    fn plain_grass_scene(
        &self,
        project: &Project,
        source: &AppBitmapSource,
        subject: &ClientSubject,
        outfit: &OutfitSettings,
        zoom: u16,
    ) -> ClientScene {
        let zoom_i64 = i64::from(zoom.max(1));
        let view_w = ((i64::from(self.view_size.0.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
        let view_h = ((i64::from(self.view_size.1.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
        let ground = iso_stage::ground_tile(project, source);
        let stage = iso_stage::iso_stage(source, ground, view_w, view_h);
        let anchor = stage.anchor;
        let mut scene = stage.scene;
        scene.clear = Some(gfx_lib::CLIENT_BACKGROUND);
        match subject {
            ClientSubject::Npc {
                graphic,
                direction,
                action,
                frame,
            } => {
                scene.sprites.extend(npc_sprites(
                    *graphic, *direction, *action, *frame, anchor, None, source,
                ));
            }
            ClientSubject::Paperdoll {
                direction,
                action,
                frame,
                ..
            } => {
                if let Some((appearance, equipment)) =
                    subject_character(project, source, outfit, subject)
                {
                    scene.sprites.extend(character_sprites(
                        appearance, equipment, *direction, *action, *frame, anchor, source,
                    ));
                }
            }
            ClientSubject::Body {
                direction,
                action,
                frame,
                ..
            } => {
                if let Some((appearance, equipment)) =
                    subject_character(project, source, outfit, subject)
                {
                    scene.sprites.extend(character_sprites(
                        appearance, equipment, *direction, *action, *frame, anchor, source,
                    ));
                }
            }
            ClientSubject::GroundItem { graphic } => {
                scene
                    .sprites
                    .extend(ground_item_sprites(source, *graphic, 1, false, anchor));
            }
            ClientSubject::Effect { graphic, frame } => {
                if let Some((appearance, equipment)) =
                    subject_character(project, source, outfit, subject)
                {
                    scene.sprites.extend(effect_sprites(
                        *graphic,
                        *frame,
                        EffectAnchor::Actor(anchor),
                        EffectLayer::Behind,
                        source,
                    ));
                    scene.sprites.extend(character_sprites(
                        appearance,
                        equipment,
                        Direction::Down,
                        CharacterAction::Stand,
                        0,
                        anchor,
                        source,
                    ));
                    for layer in [EffectLayer::Blend, EffectLayer::Front] {
                        scene.sprites.extend(effect_sprites(
                            *graphic,
                            *frame,
                            EffectAnchor::Actor(anchor),
                            layer,
                            source,
                        ));
                    }
                }
            }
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
        }
        let camera = self
            .camera
            .map_or(Camera::at(0.0, 0.0, zoom), |(x, y)| Camera::at(x, y, zoom));
        ClientScene {
            scene,
            camera,
            place: None,
        }
    }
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

struct SubjectHooks<'a> {
    project: &'a Project,
    source: &'a AppBitmapSource,
    outfit: &'a OutfitSettings,
    subject: &'a ClientSubject,
    tile: (i32, i32),
    layer_index: Option<usize>,
    cells: Vec<(i32, i32)>,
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
        }
    }
}

impl MapHooks for SubjectHooks<'_> {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile != self.tile {
            return;
        }
        if let ClientSubject::GroundItem { graphic } = self.subject {
            scene
                .sprites
                .extend(ground_item_sprites(self.source, *graphic, 1, false, anchor));
        }
    }

    fn players(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile != self.tile {
            return;
        }
        match self.subject {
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
            } => {
                if let Some((appearance, equipment)) =
                    subject_character(self.project, self.source, self.outfit, self.subject)
                {
                    scene.sprites.extend(character_sprites(
                        appearance,
                        equipment,
                        *direction,
                        *action,
                        *frame,
                        anchor,
                        self.source,
                    ));
                }
            }
            ClientSubject::Effect { graphic, frame } => {
                if let Some((appearance, equipment)) =
                    subject_character(self.project, self.source, self.outfit, self.subject)
                {
                    scene.sprites.extend(effect_sprites(
                        *graphic,
                        *frame,
                        EffectAnchor::Actor(anchor),
                        EffectLayer::Behind,
                        self.source,
                    ));
                    scene.sprites.extend(character_sprites(
                        appearance,
                        equipment,
                        Direction::Down,
                        CharacterAction::Stand,
                        0,
                        anchor,
                        self.source,
                    ));
                    for layer in [EffectLayer::Blend, EffectLayer::Front] {
                        scene.sprites.extend(effect_sprites(
                            *graphic,
                            *frame,
                            EffectAnchor::Actor(anchor),
                            layer,
                            self.source,
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if tile != self.tile {
            return;
        }
        if let ClientSubject::Npc {
            graphic,
            direction,
            action,
            frame,
        } = self.subject
        {
            scene.sprites.extend(npc_sprites(
                *graphic,
                *direction,
                *action,
                *frame,
                anchor,
                None,
                self.source,
            ));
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
