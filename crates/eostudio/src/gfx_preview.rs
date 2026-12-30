//! Shared preview rendering helpers for graphics documents, pickers and item
//! previews (M4.5 F4/F7a).
//!
//! Renderer scenes clear to an opaque colour, while bevel icon lists and
//! pickers want transparent thumbnails. The helpers here rasterise a scene to
//! a small image and key pure black to transparent (the client's colour key),
//! then scale it with nearest-neighbour sampling into a square icon.
//!
//! Sheet-based thumbnails (F7a) crop a representative frame to its non-
//! transparent bounds and scale it up with nearest-neighbour sampling to fill
//! the 64×64 cell. Paperdoll sheets use their first non-empty layer frame
//! (for example the visible front hair top rather than the empty base frame),
//! effects use the most opaque frame across their enabled layers, and NPCs
//! crop their standing frame to the sprite bounds. The full-size image used by
//! rich tooltips is the same keyed frame at its native resolution.
#![allow(dead_code)]

use bevel::Image;
use eostudio_core::gfx_frames::{
    self, FrameAction, FrameFacing, FrameInfo, FrameMode, PreviewWeapon,
};
use eostudio_core::gfx_ids;
use eostudio_core::gfx_lib::GraphicBackdrop;
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::gfx_sheet::{SheetFrame, SheetRole};
use eostudio_core::project::Project;
use eostudio_core::schema::{Anchor, AnimationRule, DrawPass, GraphicLayerDef};
use eostudio_render::effects::{
    EffectAnchor, EffectLayer, effect_flags_with, effect_sprites, ground_item_sprites,
};
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Direction, Equipment,
    Gender, IRect, NpcAction, Rgba8, Scene, Sprite, character_sprites, effect_timing_with,
    npc_preview_sprites, rasterise,
};

use crate::bitmap_source::AppBitmapSource;
use crate::iso_stage::iso_stage as build_iso_stage;
use crate::iso_stage::{self, IsoStage};
use crate::outfit::OutfitSettings;

/// Edge of the square thumbnail cell for graphics documents and pickers.
pub const THUMBNAIL_CELL: u32 = 64;

/// A bitmap plus an optional source crop and colour-key mode, used by rich
/// tooltips to render a full-size frame and cache the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageSpec {
    pub bitmap: BitmapRef,
    pub crop: Option<(i32, i32, i32, i32)>,
    /// Key the client's `(1, 32)` pixel colour as transparent as well as black
    /// (the paperdoll hat layers: `docs/rendering/actors.md` §0.1).
    pub key_pixel: bool,
}

/// Renders a full-size image for `spec` on the backdrop `graphic_backdrop`
/// returns (near-black for ground and unkeyed interface art, see-through for
/// sprites).
pub fn full_image(spec: &ImageSpec, source: &AppBitmapSource) -> Option<Image> {
    let raw = source.pixels(spec.bitmap)?;
    let pixel_key = spec.key_pixel.then(|| pixel_key_color(&raw));
    let mut image = (*raw).clone();
    if let Some((x, y, width, height)) = spec.crop {
        image = crop_irect(&image, IRect::new(x, y, width, height))?;
    }
    let keyed = gfx_lib::resource_uses_black_key_for_gfx(spec.bitmap.gfx.into(), spec.bitmap.id);
    let backdrop = gfx_lib::graphic_backdrop_for_gfx(spec.bitmap.gfx.into(), spec.bitmap.id, None);
    apply_key_and_backdrop(&mut image, keyed, pixel_key, backdrop);
    Some(image_from_rgba8(&image))
}

/// Rasterises `scene` (using opaque black as the clear colour) into an image
/// with pure black pixels made transparent, optionally scaled to fit a
/// `fit`x`fit` square.
pub fn scene_thumbnail(
    scene: &Scene,
    source: &AppBitmapSource,
    width: u32,
    height: u32,
    fit: Option<u32>,
) -> Image {
    let mut scene = scene.clone();
    scene.clear = Some([0, 0, 0]);
    let rendered = rasterise(&scene, source, width, height, Camera::identity());
    let keyed = key_black(rendered);
    match fit {
        Some(target) => scale_to_square_with_bg(&keyed, target, [0, 0, 0, 0]),
        None => image_from_rgba8(&keyed),
    }
}

/// A single bitmap (with optional source crop) on the default backdrop for
/// its library and resource.
pub fn bitmap_thumbnail(
    source: &AppBitmapSource,
    bitmap: BitmapRef,
    crop: Option<(u32, u32, u32, u32)>,
    fit: Option<u32>,
) -> Option<Image> {
    bitmap_thumbnail_with_layer(source, bitmap, crop, fit, None)
}

/// A single bitmap on the backdrop of a known map graphic layer, if any.
pub fn bitmap_thumbnail_with_layer(
    source: &AppBitmapSource,
    bitmap: BitmapRef,
    crop: Option<(u32, u32, u32, u32)>,
    fit: Option<u32>,
    layer: Option<&GraphicLayerDef>,
) -> Option<Image> {
    let image = source.pixels(bitmap)?;
    let cropped = match crop {
        Some((x, y, width, height)) => crop_rgba(&image, x, y, width, height),
        None => (*image).clone(),
    };
    let mut keyed = cropped;
    let keyed_black = gfx_lib::resource_uses_black_key_for_gfx(bitmap.gfx.into(), bitmap.id);
    let backdrop = gfx_lib::graphic_backdrop_for_gfx(bitmap.gfx.into(), bitmap.id, layer);
    apply_key_and_backdrop(&mut keyed, keyed_black, None, backdrop);
    Some(match fit {
        Some(target) => scale_to_square_with_bg(&keyed, target, backdrop.rgba()),
        None => image_from_rgba8(&keyed),
    })
}

/// The backdrop behind a bitmap shown on its own, with an optional map layer.
pub fn bitmap_backdrop(
    file: &str,
    resource: u32,
    layer: Option<&GraphicLayerDef>,
) -> GraphicBackdrop {
    gfx_lib::graphic_backdrop(file, resource, layer)
}

/// Whether a keyed thumbnail has at least one opaque pixel (an all-black
/// source on a keyed library becomes fully transparent and counts as blank).
pub fn image_has_visible_pixels(image: &Image) -> bool {
    image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != 0)
}

/// Number of character-body skins in the project's `gfx008` `StandSheet`
/// (resource 101): rows = bitmap height / 58 (`docs/rendering/actors.md`
/// §2.2). Falls back to the 0.3.29K maximum when the bitmap is unavailable.
pub fn body_skins(source: &AppBitmapSource) -> u32 {
    let height = source
        .size(BitmapRef::new(8, 101))
        .map_or(0, |(_, height)| height);
    gfx_lib::body_skin_count(height)
}

/// The keyed representative frame of an NPC graphic for icons and thumbnails.
///
/// Ancient Wraith (graphic 171: `gfx021` stand/walk resources 6901–6912 are
/// all black and keyed out; only attack frames 6913–6918 have visible art)
/// uses its first visible frame for icons. Previews and map markers use the
/// same fallback through `npc_preview_sprites` (`eostudio_render::actors`), so
/// the graphic is visible there too instead of showing only the ground.
pub fn npc_representative_frame_image(
    source: &AppBitmapSource,
    graphic: i64,
) -> Option<(BitmapRef, Image)> {
    eostudio::thumbs::npc_representative_frame_with(
        &source.client_tables(),
        graphic,
        |resource_id| {
            let raw = source.pixels(BitmapRef::new(21, resource_id))?;
            let mut image = (*raw).clone();
            key_black_in_place(&mut image);
            Some(image)
        },
        |image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0)
        },
    )
    .map(|(resource_id, keyed)| (BitmapRef::new(21, resource_id), image_from_rgba8(&keyed)))
}

/// The representative image of a graphics library entry at source
/// resolution, keyed and composited on the default backdrop for its library
/// and resource.
pub fn entry_keyed_image(source: &AppBitmapSource, file: &str, entry: &GfxEntry) -> Option<Rgba8> {
    entry_keyed_image_with_layer(source, file, entry, None)
}

/// Like [`entry_keyed_image`] with a known map graphic layer deciding the
/// backdrop (Ground on near-black, Top see-through).
pub fn entry_keyed_image_with_layer(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    layer: Option<&GraphicLayerDef>,
) -> Option<Rgba8> {
    let layout = gfx_lib::library_info(file)?.layout;
    let gfx = gfx_lib::library_number(file)? as u16;
    let primary = entry.primary_resource(file).unwrap_or(entry.id);
    let backdrop = gfx_lib::graphic_backdrop(file, primary, layer);
    match layout {
        LibraryLayout::Sheets(SheetKind::Effect) => effect_best_frame(source, gfx, entry, backdrop),
        LibraryLayout::Sheets(kind) if gfx_lib::paperdoll_slot(file) == Some(kind) => {
            paperdoll_representative(source, gfx, kind, entry, backdrop)
        }
        LibraryLayout::Sheets(SheetKind::Npc) => {
            // Blank stand-frame NPCs (Ancient Wraith, graphic 171) use their
            // first visible frame for thumbnails, pickers and tooltips, the
            // same fallback as record icons (`npc_representative_frame`).
            eostudio::thumbs::npc_representative_frame_with(
                &source.client_tables(),
                i64::from(entry.id),
                |resource_id| {
                    let raw = source.pixels(BitmapRef::new(gfx, resource_id))?;
                    let mut image = (*raw).clone();
                    let keyed = gfx_lib::resource_uses_black_key(file, resource_id);
                    apply_key_and_backdrop(&mut image, keyed, None, backdrop);
                    Some(image)
                },
                |image| {
                    image
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[3] != 0)
                },
            )
            .map(|(_, image)| image)
        }
        LibraryLayout::CharacterBodies => {
            if entry.resources.is_empty() {
                body_representative(source, entry.id)
            } else {
                let raw = source.pixels(BitmapRef::new(gfx, entry.id))?;
                let mut image = (*raw).clone();
                let keyed = gfx_lib::resource_uses_black_key(file, entry.id);
                apply_key_and_backdrop(&mut image, keyed, None, backdrop);
                Some(image)
            }
        }
        LibraryLayout::Sheets(_)
        | LibraryLayout::OffsetResources { .. }
        | LibraryLayout::Resources => {
            let primary = entry.primary_resource(file)?;
            let raw = source.pixels(BitmapRef::new(gfx, primary))?;
            let mut image = (*raw).clone();
            if let Some(rect) = gfx_ids::source_rect(file) {
                image = crop_irect(
                    &image,
                    IRect::new(
                        rect.x as i32,
                        rect.y as i32,
                        rect.width as i32,
                        rect.height as i32,
                    ),
                )
                .unwrap_or(image);
            }
            let keyed = gfx_lib::resource_uses_black_key(file, primary);
            apply_key_and_backdrop(&mut image, keyed, None, backdrop);
            Some(image)
        }
    }
}

/// The representative image of one graphics library entry at its native
/// resolution, used by rich tooltips.
pub fn entry_full_image(source: &AppBitmapSource, file: &str, entry: &GfxEntry) -> Option<Image> {
    entry_full_image_with_layer(source, file, entry, None)
}

/// [`entry_full_image`] with a known map graphic layer.
pub fn entry_full_image_with_layer(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    layer: Option<&GraphicLayerDef>,
) -> Option<Image> {
    let keyed = entry_keyed_image_with_layer(source, file, entry, layer)?;
    Some(image_from_rgba8(&keyed))
}

/// The default square thumbnail for one graphics library entry (F7a).
///
/// The representative frame is cropped to its non-transparent bounds and
/// nearest-neighbour scaled to fill [`THUMBNAIL_CELL`] in both axes at aspect.
pub fn entry_thumbnail(
    _project: &Project,
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
) -> Option<Image> {
    entry_thumbnail_with_layer(_project, source, file, entry, None)
}

/// [`entry_thumbnail`] with a known map graphic layer deciding the backdrop.
pub fn entry_thumbnail_with_layer(
    _project: &Project,
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    layer: Option<&GraphicLayerDef>,
) -> Option<Image> {
    let keyed = entry_keyed_image_with_layer(source, file, entry, layer)?;
    let primary = entry.primary_resource(file).unwrap_or(entry.id);
    let background = gfx_lib::graphic_backdrop(file, primary, layer).rgba();
    Some(crop_and_scale_to_square_with_bg(
        &keyed,
        THUMBNAIL_CELL,
        background,
    ))
}

/// Full-size preview of a standalone interface bitmap (`gfx001`/`gfx002`) on
/// its backdrop of `width`×`height`, scaled to fit with nearest-neighbour
/// sampling. Unkeyed interface art uses black as paint, so black pixels stay
/// opaque; keyed interface resources are see-through.
pub fn entry_interface_preview(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    width: u32,
    height: u32,
) -> Option<Image> {
    let image = entry_keyed_image(source, file, entry)?;
    let primary = entry.primary_resource(file).unwrap_or(entry.id);
    let background = gfx_lib::graphic_backdrop(file, primary, None).rgba();
    Some(scale_rgba_to_fit(&image, width, height, background))
}

/// Whether `entry` is standalone artwork rather than a sprite of its
/// library's kind, so it should be shown as a plain bitmap on the black
/// backdrop instead of stretched over the isometric stage.
///
/// Besides the interface libraries (`gfx001`/`gfx002`), map layer libraries
/// address sprites by resource `graphic + 100` with graphic >= 1
/// (`Gfx_maptiles.cpp:66`, `docs/rendering/map.md` §1.1), so resources below
/// 101 — the copyright bitmap at resource 1, and the item-slot pillow at
/// 100 — are not map sprites. A resource whose dimensions cannot be a sprite
/// of its schema layer's animation and anchor kind is also shown plain.
pub fn entry_is_plain_bitmap(source: &AppBitmapSource, file: &str, entry: &GfxEntry) -> bool {
    if gfx_lib::is_interface_library(file) {
        return true;
    }
    let Some(layer) = source.map_layer_for_file(file) else {
        return false;
    };
    let Some(resource) = entry.primary_resource(file) else {
        return true;
    };
    if i64::from(resource) < i64::from(layer.resource_offset) + 1 {
        return true;
    }
    let Some(gfx) = gfx_lib::library_number(file).and_then(|n| u16::try_from(n).ok()) else {
        return true;
    };
    let Some((width, height)) = source.size(BitmapRef::new(gfx, resource)) else {
        return true;
    };
    !is_map_layer_sprite(&layer, width, height)
}

fn is_map_layer_sprite(
    layer: &eostudio_core::schema::GraphicLayerDef,
    width: u32,
    height: u32,
) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    let frames = u32::from(layer.animation_frames.max(1));
    match layer.animation {
        // Ground/top tiles are 64×32 bitmaps, or multi-frame strips of 64×32
        // frames (`Gfx_tile.cpp:33-53`, `docs/rendering/map.md` §6.1). The
        // client art has a few 63/65 px tiles, so allow a small margin.
        eostudio_core::schema::AnimationRule::Tile => {
            height == 32
                && ((60..=100).contains(&width)
                    || (width > layer.animation_threshold
                        && width.is_multiple_of(frames)
                        && (60..=100).contains(&(width / frames))))
        }
        // Walls are single bitmaps or a multi-frame sheet of narrow frames
        // (`Gfx_wall.cpp:33-53`).
        eostudio_core::schema::AnimationRule::Wall => {
            (20..=80).contains(&width)
                || (width > layer.animation_threshold
                    && width.is_multiple_of(frames)
                    && (20..=80).contains(&(width / frames)))
        }
        // Upper tile overlays are 64 px wide (`docs/rendering/map.md` §3.6).
        eostudio_core::schema::AnimationRule::None
            if layer.anchor == Anchor::TopLeft && layer.offset_y <= -32 =>
        {
            width == 64 && (8..=64).contains(&height)
        }
        // Objects, masks and shadows vary in size, but a bitmap larger than
        // half a tile viewport is not a map sprite/overlay of that layer.
        _ => width <= 512 && height <= 512,
    }
}

/// Full-size preview of a standalone/plain bitmap on an opaque black canvas
/// of `width`×`height`, scaled to fit with nearest-neighbour sampling. Unlike
/// [`entry_interface_preview`] no colour key or crop is applied: the source
/// bitmap is drawn as stored on the black backdrop.
pub fn entry_plain_preview(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    width: u32,
    height: u32,
) -> Option<Image> {
    let resource = entry.primary_resource(file)?;
    let gfx = u16::try_from(gfx_lib::library_number(file)?).ok()?;
    let raw = source.pixels(BitmapRef::new(gfx, resource))?;
    let background = gfx_lib::graphic_backdrop(file, resource, None).rgba();
    Some(scale_rgba_to_fit(&raw, width, height, background))
}

/// A keyed paperdoll layer frame at native resolution: the first resource in
/// the sheet that has visible pixels (hair base frame 0 is empty while the
/// front hair top frame 1 carries the style). Hat layers also key their
/// `(1, 32)` transparent colour.
fn paperdoll_representative(
    source: &AppBitmapSource,
    gfx: u16,
    kind: SheetKind,
    entry: &GfxEntry,
    backdrop: GraphicBackdrop,
) -> Option<Rgba8> {
    let hat = kind == SheetKind::Hat;
    let mut first_keyed: Option<Rgba8> = None;
    for &resource in &entry.resources {
        let raw = source.pixels(BitmapRef::new(gfx, resource))?;
        let pixel_key = hat.then(|| pixel_key_color(&raw));
        let mut image = (*raw).clone();
        apply_key_and_backdrop(&mut image, true, pixel_key, backdrop);
        if first_keyed.is_none() {
            first_keyed = Some(image.clone());
        }
        if has_opaque(&image) {
            return Some(image);
        }
    }
    first_keyed
}

/// A `gfx008` skin's standing body crop from `StandSheet` resource 101.
///
/// `GetStandFrameRect(gender=0, Down, skin)` is `left = 36*g + 18*facing = 0`,
/// `top = 58 * clamp(skin, 0, 11)`, 18×58 (`K/Gfx_global_sprites.cpp:115-132`;
/// `docs/rendering/actors.md` §2.2).
fn body_representative(source: &AppBitmapSource, skin: u32) -> Option<Rgba8> {
    let raw = source.pixels(BitmapRef::new(8, 101))?;
    let skin = i64::from(skin.min(gfx_lib::BODY_SKIN_COUNT.saturating_sub(1)));
    let crop = crop_irect(&raw, IRect::new(0, i32::try_from(58 * skin).ok()?, 18, 58))?;
    let mut image = crop;
    key_black_in_place(&mut image);
    Some(image)
}

/// The most opaque frame across an effect's enabled layers, keyed and cropped
/// to that frame's sheet cell. Effects are shown as this static frame instead
/// of an animated thumbnail: a list image is a fixed `Image`, and scanning the
/// frames once per entry keeps the graphics document cheap to open.
fn effect_best_frame(
    source: &AppBitmapSource,
    gfx: u16,
    entry: &GfxEntry,
    backdrop: GraphicBackdrop,
) -> Option<Rgba8> {
    let graphic = i64::from(entry.id);
    if graphic <= 0 {
        return None;
    }
    let effect_id = u8::try_from(graphic - 1).ok()?;
    let tables = source.client_tables();
    let timing = effect_timing_with(&tables, effect_id)?;
    let flags = effect_flags_with(&tables, effect_id)?;
    let ids = gfx_ids::spell_effect_layers(graphic)?;
    let frames = u32::from(timing.frames.max(1));
    let mut best: Option<(usize, Rgba8)> = None;
    for layer in EffectLayer::ALL {
        if !flags.enabled(layer) {
            continue;
        }
        let resource = ids[layer.resource_offset() as usize];
        if !entry.resources.contains(&resource) {
            continue;
        }
        let bitmap = BitmapRef::new(gfx, resource);
        let Some(raw) = source.pixels(bitmap) else {
            continue;
        };
        let (width, height) = (raw.width, raw.height);
        for frame in 0..frames {
            let Some(rect) = gfx_ids::effect_frame_rect(width, height, frames, frame) else {
                continue;
            };
            let Some(mut crop) = crop_irect(
                &raw,
                IRect::new(
                    rect.x as i32,
                    rect.y as i32,
                    rect.width as i32,
                    rect.height as i32,
                ),
            ) else {
                continue;
            };
            apply_key_and_backdrop(&mut crop, true, None, backdrop);
            let opaque = opaque_count(&crop);
            if best
                .as_ref()
                .is_none_or(|(best_opaque, _)| opaque > *best_opaque)
            {
                best = Some((opaque, crop));
            }
        }
    }
    best.map(|(_, image)| image)
}

/// The paperdoll frame is 68 px wide and blitted centred on the tile at
/// `screen_x` (`Gfx_global_sprites.cpp:1118-1134`), but the composited body
/// layers are centred at local x ≈ 43 (`Sys_players.cpp:621`: stand body at
/// x offset 34 plus half its 18 px crop), 9 px right of the frame centre 34.
/// Shift preview characters left by that difference so the visible body is
/// centred on the centre tile diamond.
const CHARACTER_STAGE_SHIFT_X: i32 = -9;

pub(crate) fn character_stage_anchor(stage_anchor: (i32, i32)) -> (i32, i32) {
    (stage_anchor.0 + CHARACTER_STAGE_SHIFT_X, stage_anchor.1)
}

fn paperdoll_scene_from_parts(
    source: &AppBitmapSource,
    iso_ground: Option<BitmapRef>,
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> Scene {
    let stage = build_iso_stage(source, iso_ground, 220, 200);
    let sparse = character_sprites(
        appearance,
        equipment,
        direction,
        action,
        frame,
        character_stage_anchor(stage.anchor),
        source,
    );
    iso_stage::with_sprites(stage, sparse)
}

/// Applies the weapon category a frame's client pose needs; a frame that is
/// only drawn with a ranged weapon gets a bow, a melee frame gets a sword.
pub(crate) fn apply_preview_weapon(
    equipment: &mut Equipment,
    own_weapon: bool,
    need: PreviewWeapon,
) {
    use eostudio_render::{DollGraphic, EquipSlot};
    match need {
        PreviewWeapon::Any => {}
        PreviewWeapon::Melee => {
            if !own_weapon
                && equipment
                    .weapon
                    .is_none_or(|weapon| weapon.is_ranged_weapon())
            {
                equipment.weapon = Some(DollGraphic::with_slot(1, EquipSlot::Weapon));
            }
        }
        PreviewWeapon::Ranged => {
            if !own_weapon
                && equipment
                    .weapon
                    .is_none_or(|weapon| !weapon.is_ranged_weapon())
            {
                equipment.weapon = Some(DollGraphic::with_slot(42, EquipSlot::Weapon));
            }
        }
    }
}

fn frame_facing_direction(facing: Option<FrameFacing>) -> Direction {
    match facing.unwrap_or(FrameFacing::Down) {
        FrameFacing::Down => Direction::Down,
        FrameFacing::Left => Direction::Left,
    }
}

fn frame_character_action(action: FrameAction) -> CharacterAction {
    match action {
        FrameAction::Stand | FrameAction::AltAttack => CharacterAction::Stand,
        FrameAction::Walk => CharacterAction::Walk,
        FrameAction::Attack => CharacterAction::Attack,
        FrameAction::Ranged => CharacterAction::Ranged,
        FrameAction::Cast => CharacterAction::Cast,
        FrameAction::SitChair => CharacterAction::SitChair,
        FrameAction::SitFloor => CharacterAction::SitFloor,
    }
}

fn frame_npc_action(action: FrameAction) -> NpcAction {
    match action {
        FrameAction::Walk => NpcAction::Walk,
        FrameAction::Attack => NpcAction::Attack,
        FrameAction::AltAttack => NpcAction::AltAttack,
        _ => NpcAction::Stand,
    }
}

fn frame_picture_scene(
    source: &AppBitmapSource,
    file: &str,
    frame: Option<&SheetFrame>,
) -> Option<Scene> {
    let frame = frame?;
    let gfx = u16::try_from(gfx_lib::library_number(file)?).ok()?;
    let bitmap = BitmapRef::new(gfx, frame.resource);
    let _ = source.size(bitmap)?;
    let mut scene = Scene::new();
    scene.clear = Some(gfx_lib::CLIENT_BACKGROUND);
    let width = i32::try_from(frame.rect.width).unwrap_or(i32::MAX);
    let height = i32::try_from(frame.rect.height).unwrap_or(i32::MAX);
    let src_rect = IRect::new(
        i32::try_from(frame.rect.x).unwrap_or(i32::MAX),
        i32::try_from(frame.rect.y).unwrap_or(i32::MAX),
        width,
        height,
    );
    scene.sprites.push(Sprite {
        src: bitmap,
        src_rect: Some(src_rect),
        dst: ((220 - width).max(0) / 2, (200 - height).max(0) / 2),
        flip_x: false,
        blend: Blend::Keyed,
    });
    Some(scene)
}

/// Builds the preview scene for one selected sheet frame using the shared
/// client frame table (`gfx_frames`).
#[allow(clippy::too_many_arguments)]
pub fn frame_preview_scene(
    source: &AppBitmapSource,
    file: &str,
    entry_id: u32,
    frame: Option<&SheetFrame>,
    info: &FrameInfo,
    animate: bool,
    passes: u64,
    effect_frame: u32,
    iso_ground: Option<BitmapRef>,
) -> Option<Scene> {
    let layout = gfx_lib::library_info(file)?.layout;
    match info.mode {
        FrameMode::Unused | FrameMode::Picture => {
            return frame_picture_scene(source, file, frame);
        }
        FrameMode::MapItemGround => {
            let stage = build_iso_stage(source, iso_ground, 220, 200);
            let sprites = ground_item_sprites(source, i64::from(entry_id), 1, false, stage.anchor);
            return Some(iso_stage::with_sprites(stage, sprites));
        }
        FrameMode::MapItemIcon => {
            return frame_picture_scene(source, file, frame);
        }
        FrameMode::SpellIcon { highlighted } => {
            let entry = GfxEntry {
                id: entry_id,
                resources: frame.map(|f| vec![f.resource]).unwrap_or_default(),
            };
            return Some(spell_icon_scene(source, &entry, highlighted));
        }
        FrameMode::Effect {
            frame: selected_frame,
        } => {
            let stage = build_iso_stage(source, iso_ground, 220, 200);
            let frame_index = if animate {
                effect_frame
            } else {
                selected_frame
            };
            let mut sprites = Vec::new();
            for layer in EffectLayer::ALL {
                sprites.extend(effect_sprites(
                    i64::from(entry_id),
                    frame_index,
                    EffectAnchor::Actor(stage.anchor),
                    layer,
                    source,
                ));
            }
            return Some(iso_stage::with_sprites(stage, sprites));
        }
        FrameMode::Actor => {}
    }
    let direction = frame_facing_direction(info.facing);
    match layout {
        LibraryLayout::Sheets(SheetKind::Npc) => {
            let stage = build_iso_stage(source, iso_ground, 220, 200);
            let action = frame_npc_action(info.action);
            let idle = eostudio_render::npc_graphic_info_with(
                &source.client_tables(),
                i64::from(entry_id),
            )
            .is_some_and(|row| row.idle_animation);
            let step = gfx_frames::preview_npc_step(info.action, info.step, animate, passes, idle);
            let sprites = npc_preview_sprites(
                i64::from(entry_id),
                direction,
                action,
                step,
                stage.anchor,
                None,
                source,
            );
            Some(iso_stage::with_sprites(stage, sprites))
        }
        LibraryLayout::CharacterBodies => {
            let (skin, gender) = match frame.map(|f| f.role) {
                Some(SheetRole::Body { skin, gender, .. }) => (skin, gender),
                _ => (entry_id, 0),
            };
            let action = frame_character_action(info.action);
            let step = gfx_frames::preview_character_step(info.action, info.step, animate, passes);
            Some(body_scene(
                source,
                iso_ground,
                skin,
                gender == 1,
                direction,
                action,
                step,
            ))
        }
        LibraryLayout::Sheets(kind)
            if matches!(
                kind,
                SheetKind::Hair
                    | SheetKind::Boots
                    | SheetKind::Armor
                    | SheetKind::Hat
                    | SheetKind::Weapon
                    | SheetKind::Shield
            ) =>
        {
            let male = gfx_lib::paperdoll_is_male(file);
            let gender = if male { Gender::Male } else { Gender::Female };
            let mut appearance = Appearance::new(gender);
            let mut equipment = Equipment::none();
            let offset = match frame.map(|f| f.role) {
                Some(SheetRole::Paperdoll { offset, .. }) => offset,
                _ => 0,
            };
            let doll = |slot| {
                Some(eostudio_render::DollGraphic::with_slot(
                    i64::from(entry_id),
                    slot,
                ))
            };
            match kind {
                SheetKind::Hair => {
                    appearance.hair_style = i64::from(entry_id);
                    appearance.hair_color = i64::from(offset / 4);
                }
                SheetKind::Boots => equipment.boots = doll(eostudio_render::EquipSlot::Boots),
                SheetKind::Armor => equipment.armor = doll(eostudio_render::EquipSlot::Armor),
                SheetKind::Hat => equipment.hat = doll(eostudio_render::EquipSlot::Hat),
                SheetKind::Weapon => equipment.weapon = doll(eostudio_render::EquipSlot::Weapon),
                SheetKind::Shield => equipment.shield = doll(eostudio_render::EquipSlot::Shield),
                _ => {}
            }
            apply_preview_weapon(&mut equipment, kind == SheetKind::Weapon, info.weapon);
            let action = frame_character_action(info.action);
            let step = gfx_frames::preview_character_step(info.action, info.step, animate, passes);
            Some(paperdoll_scene_from_parts(
                source, iso_ground, appearance, equipment, direction, action, step,
            ))
        }
        _ => frame_picture_scene(source, file, frame),
    }
}

/// Scene for a paperdoll sheet on a default character of the library's gender,
/// drawn over the isometric preview stage.
#[allow(clippy::too_many_arguments)]
pub fn paperdoll_scene(
    source: &AppBitmapSource,
    iso_ground: Option<BitmapRef>,
    file: &str,
    kind: SheetKind,
    value: u32,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> Scene {
    use eostudio_render::{DollGraphic, EquipSlot};
    let male = gfx_lib::paperdoll_is_male(file);
    let gender = if male { Gender::Male } else { Gender::Female };
    let mut appearance = Appearance::new(gender);
    let mut equipment = Equipment::none();
    let doll = |slot| Some(DollGraphic::with_slot(i64::from(value), slot));
    match kind {
        SheetKind::Hair => {
            // `h = 40*hair_style + 4*hair_color + 61` (`Sys_players.cpp:544`).
            // The sheet id is the hair style; colour 0 is the first block.
            appearance.hair_style = i64::from(value);
            appearance.hair_color = 0;
        }
        SheetKind::Boots => equipment.boots = doll(EquipSlot::Boots),
        SheetKind::Armor => equipment.armor = doll(EquipSlot::Armor),
        SheetKind::Hat => equipment.hat = doll(EquipSlot::Hat),
        SheetKind::Weapon => equipment.weapon = doll(EquipSlot::Weapon),
        SheetKind::Shield => equipment.shield = doll(EquipSlot::Shield),
        _ => {}
    }
    paperdoll_scene_from_parts(
        source, iso_ground, appearance, equipment, direction, action, frame,
    )
}

/// Scene for a paperdoll sheet painted in Paint: the current sheet entry
/// overrides its own slot, while the project outfit supplies the other worn
/// pieces and appearance. The client draws these layers in its own order
/// (`../eo-verity/client/game-0.3.29k/Sys_players.cpp:542-588`;
/// `docs/rendering/actors.md` §2.1-2.3).
#[allow(clippy::too_many_arguments)]
pub fn paperdoll_scene_with_outfit(
    source: &AppBitmapSource,
    iso_ground: Option<BitmapRef>,
    project: &Project,
    outfit: &OutfitSettings,
    file: &str,
    kind: SheetKind,
    value: u32,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> Scene {
    use eostudio_render::{DollGraphic, EquipSlot};
    let gender = if gfx_lib::paperdoll_is_male(file) {
        Gender::Male
    } else {
        Gender::Female
    };
    let mut appearance = outfit.appearance(gender);
    // The painted sheet belongs to its library's gendered body.
    appearance.gender = gender;
    appearance.skin = appearance
        .skin
        .clamp(0, i64::from(body_skins(source).max(1)).saturating_sub(1));
    let own_doll = match kind {
        SheetKind::Hair => {
            appearance.hair_style = i64::from(value);
            None
        }
        SheetKind::Boots => Some(DollGraphic::with_slot(i64::from(value), EquipSlot::Boots)),
        SheetKind::Armor => Some(DollGraphic::with_slot(i64::from(value), EquipSlot::Armor)),
        SheetKind::Hat => Some(DollGraphic::with_slot(i64::from(value), EquipSlot::Hat)),
        SheetKind::Weapon => Some(DollGraphic::with_slot(i64::from(value), EquipSlot::Weapon)),
        SheetKind::Shield => Some(DollGraphic::with_slot(i64::from(value), EquipSlot::Shield)),
        _ => None,
    };
    let equipment = outfit.equipment(project, own_doll);
    paperdoll_scene_from_parts(
        source, iso_ground, appearance, equipment, direction, action, frame,
    )
}

/// Scene for one character-body skin (`gfx008` resources 101–109), drawn over
/// the iso stage with the client's sheet crops and kind layers.
#[allow(clippy::too_many_arguments)]
pub fn body_scene(
    source: &AppBitmapSource,
    iso_ground: Option<BitmapRef>,
    skin: u32,
    male: bool,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> Scene {
    let appearance = Appearance {
        gender: if male { Gender::Male } else { Gender::Female },
        skin: i64::from(skin),
        hair_style: 0,
        hair_color: 0,
    };
    let stage = build_iso_stage(source, iso_ground, 220, 200);
    let sprites = character_sprites(
        appearance,
        Equipment::none(),
        direction,
        action,
        frame,
        character_stage_anchor(stage.anchor),
        source,
    );
    iso_stage::with_sprites(stage, sprites)
}

/// The client's spell/skill panel cell for one `gfx025` icon
/// (`docs/rendering/effects.md` §2.4): a clean 2x excerpt of the skills panel
/// around a grid cell (`gfx002` resource 162, `PanelBackground_Skills`,
/// `Gfx_interface.h:77`), the hovered slot frame from `control_sheet`
/// (`gfx002` resource 127, state 1 at source `(49, 442)-(91, 478)`,
/// `Gfx_interface.cpp:696-704`), and the icon at panel-relative `(105, 11)`
/// offset by one cell (`Gfx_interface.cpp:2306-2321`). Hovering selects
/// frame 1 of the icon sheet (`GetIconRect(1)`).
///
/// The returned scene is in a 110×100 view-space so the preview renders it at
/// 2× with nearest-neighbour sampling (`Camera` zoom 200%), filling the
/// 220×200 viewport with the panel excerpt and no black bands.
pub fn spell_icon_scene(source: &AppBitmapSource, entry: &GfxEntry, hovered: bool) -> Scene {
    const VIEW_W: i32 = 110;
    const VIEW_H: i32 = 100;
    const CELL_W: i32 = 45;
    const CELL_H: i32 = 52;
    const COL: i32 = 4;
    const ROW: i32 = 1;
    const CROP_W: i32 = 96;
    const CROP_H: i32 = 80;
    const ICON_SHIFT: (i32, i32) = (105, 11);
    const SLOT_SHIFT: (i32, i32) = (101, 9);
    let icon_panel = (ICON_SHIFT.0 + CELL_W * COL, ICON_SHIFT.1 + CELL_H * ROW);
    let slot_panel = (SLOT_SHIFT.0 + CELL_W * COL, SLOT_SHIFT.1 + CELL_H * ROW);
    let cell_center = (icon_panel.0 + 17, icon_panel.1 + 16);
    let crop = IRect::new(
        cell_center.0 - CROP_W / 2,
        cell_center.1 - CROP_H / 2,
        CROP_W,
        CROP_H,
    );
    let crop_dst = ((VIEW_W - CROP_W) / 2, (VIEW_H - CROP_H) / 2);

    let mut scene = Scene::new();
    let panel = BitmapRef::new(2, 162);
    // Keep the margins around the excerpt the panel's own brown instead of
    // showing the viewport clear colour as a black band.
    if let Some(raw_panel) = source.pixels(panel) {
        let sample = raw_panel
            .pixel(crop.x as u32 + 3, crop.y as u32 + 3)
            .unwrap_or([112, 79, 43, 255]);
        scene.clear = Some([sample[0], sample[1], sample[2]]);
        scene.sprites.push(Sprite {
            src: panel,
            src_rect: Some(crop),
            dst: crop_dst,
            flip_x: false,
            blend: eostudio_render::Blend::Keyed,
        });
    }
    let Some(resource) = entry
        .primary_resource("gfx025")
        .or_else(|| gfx_ids::spell_icon(i64::from(entry.id)))
    else {
        return scene;
    };
    let icon = BitmapRef::new(25, resource);
    if hovered {
        let slot = BitmapRef::new(2, 127);
        if source.size(slot).is_some() {
            scene.sprites.push(Sprite {
                src: slot,
                src_rect: Some(IRect::new(49, 442, 42, 36)),
                dst: (
                    crop_dst.0 + (slot_panel.0 - crop.x),
                    crop_dst.1 + (slot_panel.1 - crop.y),
                ),
                flip_x: false,
                blend: eostudio_render::Blend::Keyed,
            });
        }
    }
    if source.size(icon).is_some() {
        let rect = gfx_ids::spell_icon_frame_rect(if hovered { 1 } else { 0 });
        scene.sprites.push(Sprite {
            src: icon,
            src_rect: Some(IRect::new(
                rect.x as i32,
                rect.y as i32,
                rect.width as i32,
                rect.height as i32,
            )),
            dst: (
                crop_dst.0 + (icon_panel.0 - crop.x),
                crop_dst.1 + (icon_panel.1 - crop.y),
            ),
            flip_x: false,
            blend: eostudio_render::Blend::Keyed,
        });
    }
    scene
}

/// `TileResource::GetFrameRect`: four-frame quarter crop when `width > 250`
/// (`Gfx_tile.cpp:33-53`; `docs/rendering/map.md` §6.1).
/// Preview for a map graphics library: the selected graphic on the iso stage,
/// anchored to the centre tile the way the map renderer places that layer
/// (`docs/rendering/map.md` §1.1, §3).
fn map_graphic_scene(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    frame: u8,
    iso_ground: Option<BitmapRef>,
) -> Option<Scene> {
    let layer = source.map_layer_for_file(file)?;
    let resource = entry.primary_resource(file)?;
    let gfx = u16::try_from(gfx_lib::library_number(file)?).ok()?;
    let bitmap = BitmapRef::new(gfx, resource);
    let (width, height) = source.size(bitmap)?;
    let width = i32::try_from(width).ok()?;
    let height = i32::try_from(height).ok()?;
    let animated_rect = || -> Option<IRect> {
        if layer.animation == AnimationRule::None
            || width <= layer.animation_threshold as i32
            || layer.animation_frames == 0
            || layer.animation_frames == 1
        {
            return None;
        }
        let frames = i32::from(layer.animation_frames);
        let frame_width = width / frames;
        if frame_width <= 0 {
            return None;
        }
        let frame = i32::from(frame % layer.animation_frames);
        Some(IRect::new(frame_width * frame, 0, frame_width, height))
    };
    let src_rect = animated_rect();
    let mut sprite = Sprite {
        src: bitmap,
        src_rect,
        dst: (0, 0),
        flip_x: false,
        blend: if layer.blend_alpha == 0 {
            Blend::Keyed
        } else {
            Blend::Alpha(layer.blend_alpha)
        },
    };
    if layer.pass == DrawPass::Ground {
        // Ground tiles repeat across the whole iso lattice.
        let frame_height = src_rect.map_or(height, |rect| rect.height);
        if frame_height == 32 {
            let stage = iso_stage::iso_stage_with_tile(source, Some((bitmap, src_rect)), 220, 200);
            // The client draws the ground pass over its RGB(8,8,8) view, so
            // the selected tile's keyed black pixels show near-black here.
            let mut scene = stage.scene;
            scene.clear = Some(gfx_lib::CLIENT_BACKGROUND);
            return Some(scene);
        }
        let stage = build_iso_stage(source, iso_ground, 220, 200);
        let frame_width = src_rect.map_or(width, |rect| rect.width);
        sprite.dst = (
            stage.anchor.0 + 32 - frame_width / 2,
            stage.anchor.1 + 16 - frame_height / 2,
        );
        return Some(iso_stage::with_sprites(stage, [sprite]));
    }
    let stage = build_iso_stage(source, iso_ground, 220, 200);
    let frame_width = src_rect.map_or(width, |rect| rect.width);
    let frame_height = src_rect.map_or(height, |rect| rect.height);
    sprite.dst = match layer.anchor {
        Anchor::TopLeft => (
            stage.anchor.0 + layer.offset_x,
            stage.anchor.1 + layer.offset_y,
        ),
        Anchor::BottomCenter => (
            stage.anchor.0 + layer.offset_x - frame_width / 2,
            stage.anchor.1 + layer.offset_y - frame_height,
        ),
        Anchor::BottomLeft => (
            stage.anchor.0 + layer.offset_x,
            stage.anchor.1 + layer.offset_y - frame_height,
        ),
    };
    Some(iso_stage::with_sprites(stage, [sprite]))
}

/// An entry preview scene for the graphics document's detail pane.
#[allow(clippy::too_many_arguments)]
pub fn entry_preview_scene(
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    direction: Direction,
    npc_action: NpcAction,
    character_action: CharacterAction,
    frame: u8,
    effect_frame: u32,
    iso_ground: Option<BitmapRef>,
    male: bool,
    hovered: bool,
) -> Option<Scene> {
    let layout = gfx_lib::library_info(file)?.layout;
    if source.is_map_library(file) {
        return map_graphic_scene(source, file, entry, frame, iso_ground);
    }
    match layout {
        gfx_lib::LibraryLayout::Sheets(SheetKind::Npc) => {
            let stage: IsoStage = build_iso_stage(source, iso_ground, 220, 200);
            let sprites = npc_preview_sprites(
                i64::from(entry.id),
                direction,
                npc_action,
                frame,
                stage.anchor,
                None,
                source,
            );
            Some(iso_stage::with_sprites(stage, sprites))
        }
        gfx_lib::LibraryLayout::CharacterBodies => {
            if entry.resources.is_empty() {
                Some(body_scene(
                    source,
                    iso_ground,
                    entry.id,
                    male,
                    direction,
                    character_action,
                    frame,
                ))
            } else {
                let bitmap = BitmapRef::new(8, entry.id);
                source.size(bitmap)?;
                let mut scene = Scene::new();
                scene.sprites.push(Sprite {
                    src: bitmap,
                    src_rect: None,
                    dst: (0, 0),
                    flip_x: false,
                    blend: eostudio_render::Blend::Keyed,
                });
                Some(scene)
            }
        }
        gfx_lib::LibraryLayout::Sheets(SheetKind::MapItem) => {
            // Draw the ground item centred on the isometric stage tile, the
            // same way the item editor's Ground preview does (`TMainForm.cpp:
            // 1679-1688`, `docs/rendering/effects.md` §1.3).
            let stage = build_iso_stage(source, iso_ground, 220, 200);
            let sprites = ground_item_sprites(source, i64::from(entry.id), 1, false, stage.anchor);
            Some(iso_stage::with_sprites(stage, sprites))
        }
        gfx_lib::LibraryLayout::Sheets(SheetKind::Effect) => {
            let stage = build_iso_stage(source, iso_ground, 220, 200);
            let mut sprites = Vec::new();
            for layer in EffectLayer::ALL {
                sprites.extend(effect_sprites(
                    i64::from(entry.id),
                    effect_frame,
                    EffectAnchor::Actor(stage.anchor),
                    layer,
                    source,
                ));
            }
            Some(iso_stage::with_sprites(stage, sprites))
        }
        gfx_lib::LibraryLayout::Sheets(kind)
            if matches!(
                kind,
                SheetKind::Hair
                    | SheetKind::Boots
                    | SheetKind::Armor
                    | SheetKind::Hat
                    | SheetKind::Weapon
                    | SheetKind::Shield
            ) =>
        {
            Some(paperdoll_scene(
                source,
                iso_ground,
                file,
                kind,
                entry.id,
                direction,
                character_action,
                frame,
            ))
        }
        gfx_lib::LibraryLayout::OffsetResources { .. } => {
            Some(spell_icon_scene(source, entry, hovered))
        }
        _ => {
            let resource = entry.primary_resource(file)?;
            let gfx = gfx_lib::library_number(file)? as u16;
            let bitmap = BitmapRef::new(gfx, resource);
            source.size(bitmap)?;
            let mut scene = Scene::new();
            scene.sprites.push(Sprite {
                src: bitmap,
                src_rect: None,
                dst: (0, 0),
                flip_x: false,
                blend: eostudio_render::Blend::Keyed,
            });
            Some(scene)
        }
    }
}

/// Replaces pure black pixels with transparent ones.
pub fn key_black(image: Rgba8) -> Rgba8 {
    let mut image = image;
    key_black_in_place(&mut image);
    image
}

fn key_black_in_place(image: &mut Rgba8) {
    key_image_in_place(image, None);
}

/// Applies one resource's colour key and composited backdrop. Keyed pure black
/// (and an optional extra pixel key) becomes transparent on a see-through
/// backdrop or [`gfx_lib::CLIENT_BACKGROUND`] on near-black; every other pixel
/// is forced opaque, matching the rasteriser, which ignores the source alpha
/// byte (`docs/rendering/actors.md` §0.1). Unkeyed interface art keeps its
/// black pixels as paint.
pub(crate) fn apply_key_and_backdrop(
    image: &mut Rgba8,
    keyed: bool,
    pixel_key: Option<[u8; 3]>,
    backdrop: GraphicBackdrop,
) {
    let pixel_key = pixel_key.filter(|color| *color != [0, 0, 0]);
    let background = gfx_lib::CLIENT_BACKGROUND;
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let is_key = keyed
            && ((pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
                || pixel_key.is_some_and(|color| {
                    pixel[0] == color[0] && pixel[1] == color[1] && pixel[2] == color[2]
                }));
        if is_key {
            match backdrop {
                GraphicBackdrop::SeeThrough => pixel.copy_from_slice(&[0, 0, 0, 0]),
                GraphicBackdrop::NearBlack => {
                    pixel.copy_from_slice(&[background[0], background[1], background[2], 255]);
                }
            }
        } else {
            pixel[3] = 255;
        }
    }
}

fn key_image_in_place(image: &mut Rgba8, pixel_key: Option<[u8; 3]>) {
    apply_key_and_backdrop(image, true, pixel_key, GraphicBackdrop::SeeThrough);
}

/// The `(1, 32)` pixel colour used by pixel-keyed hat sheets, or black when
/// the bitmap is smaller than 2x33 (`docs/rendering/actors.md` §0.1).
fn pixel_key_color(image: &Rgba8) -> [u8; 3] {
    if image.width > 1 && image.height > 32 {
        image
            .pixel(1, 32)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .unwrap_or([0, 0, 0])
    } else {
        [0, 0, 0]
    }
}

fn has_opaque(image: &Rgba8) -> bool {
    image.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0)
}

fn opaque_count(image: &Rgba8) -> usize {
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] != 0)
        .count()
}

fn image_from_rgba8(image: &Rgba8) -> Image {
    Image::from_rgba(image.width, image.height, image.pixels.clone())
        .expect("RGBA8 pixels match the image dimensions")
}

fn crop_irect(image: &Rgba8, rect: IRect) -> Option<Rgba8> {
    if rect.x < 0 || rect.y < 0 || rect.width <= 0 || rect.height <= 0 {
        return None;
    }
    let x = rect.x as u32;
    let y = rect.y as u32;
    if x >= image.width || y >= image.height {
        return None;
    }
    let width = (rect.width as u32).min(image.width - x);
    let height = (rect.height as u32).min(image.height - y);
    if width == 0 || height == 0 {
        return None;
    }
    Some(crop_rgba(image, x, y, width, height))
}

fn crop_rgba(image: &Rgba8, x: u32, y: u32, width: u32, height: u32) -> Rgba8 {
    let width = width.min(image.width.saturating_sub(x));
    let height = height.min(image.height.saturating_sub(y));
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (((y + row) * image.width + x) * 4) as usize;
        let end = start + (width * 4) as usize;
        if let Some(slice) = image.pixels.get(start..end) {
            pixels.extend_from_slice(slice);
        }
    }
    Rgba8 {
        width,
        height,
        pixels,
    }
}

fn alpha_bounds(image: &Rgba8) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut any = false;
    for y in 0..image.height {
        for x in 0..image.width {
            let at = ((y * image.width + x) * 4) as usize;
            let Some(pixel) = image.pixels.get(at..at + 4) else {
                continue;
            };
            if pixel[3] == 0 {
                continue;
            }
            any = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if any {
        Some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
    } else {
        None
    }
}

/// Crops `image` to the non-transparent bounding box and scales it with
/// nearest-neighbour sampling to fill a `target` square cell, centred.
fn crop_and_scale_to_square(image: &Rgba8, target: u32) -> Image {
    crop_and_scale_to_square_with_bg(image, target, [0, 0, 0, 0])
}

fn crop_and_scale_to_square_with_bg(image: &Rgba8, target: u32, background: [u8; 4]) -> Image {
    let Some((x, y, width, height)) = alpha_bounds(image) else {
        return scale_rgba_to_fit(image, target, target, background);
    };
    let cropped = crop_rgba(image, x, y, width, height);
    scale_to_square_with_bg(&cropped, target, background)
}

fn scale_to_square_with_bg(image: &Rgba8, target: u32, background: [u8; 4]) -> Image {
    scale_rgba_to_fit(image, target, target, background)
}

/// Scales `image` with nearest-neighbour sampling to fit `width` × `height`
/// preserving aspect, centred on a `background` canvas.
fn scale_rgba_to_fit(image: &Rgba8, width: u32, height: u32, background: [u8; 4]) -> Image {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width.saturating_mul(height) {
        pixels.extend_from_slice(&background);
    }
    let sw = u64::from(image.width);
    let sh = u64::from(image.height);
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return Image::from_rgba(width.max(1), height.max(1), pixels).expect("background canvas");
    }
    let target_w = u64::from(width);
    let target_h = u64::from(height);
    let (dw, dh) = if sw * target_h >= sh * target_w {
        let h = ((sh * target_w * 2 + sw) / (sw * 2)).clamp(1, target_h);
        (target_w, h)
    } else {
        let w = ((sw * target_h * 2 + sh) / (sh * 2)).clamp(1, target_w);
        (w, target_h)
    };
    let (dw, dh) = (dw as u32, dh as u32);
    let ox = (width - dw) / 2;
    let oy = (height - dh) / 2;
    for y in 0..dh {
        let sy = ((u64::from(y) * 2 + 1) * sh / (u64::from(dh) * 2)) as u32;
        for x in 0..dw {
            let sx = ((u64::from(x) * 2 + 1) * sw / (u64::from(dw) * 2)) as u32;
            let from = ((sy * image.width + sx) * 4) as usize;
            let to = (((y + oy) * width + x + ox) * 4) as usize;
            if let (Some(src), Some(dst)) =
                (image.pixels.get(from..from + 4), pixels.get_mut(to..to + 4))
            {
                dst.copy_from_slice(src);
            }
        }
    }
    Image::from_rgba(width, height, pixels).expect("scaled image")
}

/// Image for a `gfx025` spell icon frame 0 at native size.
pub fn spell_icon_thumbnail(source: &AppBitmapSource, resource: u32, fit: u32) -> Option<Image> {
    let rect = gfx_ids::spell_icon_frame_rect(0);
    bitmap_thumbnail(
        source,
        BitmapRef::new(25, resource),
        Some((rect.x, rect.y, rect.width, rect.height)),
        Some(fit),
    )
}

/// A frame thumbnail of one effect layer bitmap, picking the most opaque frame
/// instead of always frame 0 (F7a).
pub fn effect_thumbnail(
    source: &AppBitmapSource,
    graphic: i64,
    resource: u32,
    fit: u32,
) -> Option<Image> {
    if graphic <= 0 {
        return None;
    }
    let tables = source.client_tables();
    let timing = effect_timing_with(&tables, u8::try_from(graphic - 1).ok()?)?;
    let frames = u32::from(timing.frames.max(1));
    let bitmap = BitmapRef::new(24, resource);
    let raw = source.pixels(bitmap)?;
    let (width, height) = (raw.width, raw.height);
    let mut best: Option<(usize, Rgba8)> = None;
    for frame in 0..frames {
        let rect = gfx_ids::effect_frame_rect(width, height, frames, frame)?;
        let Some(mut crop) = crop_irect(
            &raw,
            IRect::new(
                rect.x as i32,
                rect.y as i32,
                rect.width as i32,
                rect.height as i32,
            ),
        ) else {
            continue;
        };
        key_black_in_place(&mut crop);
        let opaque = opaque_count(&crop);
        if best
            .as_ref()
            .is_none_or(|(best_opaque, _)| opaque > *best_opaque)
        {
            best = Some((opaque, crop));
        }
    }
    let (_, best) = best?;
    Some(crop_and_scale_to_square(&best, fit))
}
