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
use eostudio_core::gfx_ids;
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::project::Project;
use eostudio_render::effects::{EffectLayer, effect_flags};
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, IRect, Rgba8, Scene, effect_timing, rasterise,
};

use crate::bitmap_source::AppBitmapSource;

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

/// Renders a full-size keyed image for `spec`.
pub fn full_image(spec: &ImageSpec, source: &AppBitmapSource) -> Option<Image> {
    let raw = source.pixels(spec.bitmap)?;
    let pixel_key = spec.key_pixel.then(|| pixel_key_color(&raw));
    let mut image = (*raw).clone();
    if let Some((x, y, width, height)) = spec.crop {
        image = crop_irect(&image, IRect::new(x, y, width, height))?;
    }
    key_image_in_place(&mut image, pixel_key);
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
        Some(target) => scale_to_square(&keyed, target),
        None => image_from_rgba8(&keyed),
    }
}

/// A single bitmap (with optional source crop) as a transparent thumbnail.
pub fn bitmap_thumbnail(
    source: &AppBitmapSource,
    bitmap: BitmapRef,
    crop: Option<(u32, u32, u32, u32)>,
    fit: Option<u32>,
) -> Option<Image> {
    let image = source.pixels(bitmap)?;
    let cropped = match crop {
        Some((x, y, width, height)) => crop_rgba(&image, x, y, width, height),
        None => (*image).clone(),
    };
    let keyed = key_black(cropped);
    Some(match fit {
        Some(target) => scale_to_square(&keyed, target),
        None => image_from_rgba8(&keyed),
    })
}

/// The keyed representative image of a graphics library entry at source
/// resolution.
pub fn entry_keyed_image(source: &AppBitmapSource, file: &str, entry: &GfxEntry) -> Option<Rgba8> {
    let layout = gfx_lib::library_info(file)?.layout;
    let gfx = gfx_lib::library_number(file)? as u16;
    match layout {
        LibraryLayout::Sheets(SheetKind::Effect) => effect_best_frame(source, gfx, entry),
        LibraryLayout::Sheets(kind) if gfx_lib::paperdoll_slot(file) == Some(kind) => {
            paperdoll_representative(source, gfx, kind, entry)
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
            key_black_in_place(&mut image);
            Some(image)
        }
    }
}

/// The keyed representative image of one graphics library entry at its native
/// resolution, used by rich tooltips.
pub fn entry_full_image(source: &AppBitmapSource, file: &str, entry: &GfxEntry) -> Option<Image> {
    let keyed = entry_keyed_image(source, file, entry)?;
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
    let keyed = entry_keyed_image(source, file, entry)?;
    Some(crop_and_scale_to_square(&keyed, THUMBNAIL_CELL))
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
) -> Option<Rgba8> {
    let hat = kind == SheetKind::Hat;
    let mut first_keyed: Option<Rgba8> = None;
    for &resource in &entry.resources {
        let raw = source.pixels(BitmapRef::new(gfx, resource))?;
        let pixel_key = hat.then(|| pixel_key_color(&raw));
        let mut image = (*raw).clone();
        key_image_in_place(&mut image, pixel_key);
        if first_keyed.is_none() {
            first_keyed = Some(image.clone());
        }
        if has_opaque(&image) {
            return Some(image);
        }
    }
    first_keyed
}

/// The most opaque frame across an effect's enabled layers, keyed and cropped
/// to that frame's sheet cell. Effects are shown as this static frame instead
/// of an animated thumbnail: a list image is a fixed `Image`, and scanning the
/// frames once per entry keeps the graphics document cheap to open.
fn effect_best_frame(source: &AppBitmapSource, gfx: u16, entry: &GfxEntry) -> Option<Rgba8> {
    let graphic = i64::from(entry.id);
    if graphic <= 0 {
        return None;
    }
    let effect_id = u8::try_from(graphic - 1).ok()?;
    let timing = effect_timing(effect_id)?;
    let flags = effect_flags(effect_id)?;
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
            key_black_in_place(&mut crop);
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

/// Scene for a paperdoll sheet on a default character of the library's gender.
pub fn paperdoll_scene(
    file: &str,
    kind: SheetKind,
    value: u32,
    direction: eostudio_render::Direction,
    action: eostudio_render::CharacterAction,
    frame: u8,
) -> Scene {
    use eostudio_render::{
        ActorPreview, Appearance, CharacterAction, DollGraphic, EquipSlot, Equipment, Gender,
    };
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
    let _ = CharacterAction::Stand;
    ActorPreview::new(150, 160).character_scene(appearance, equipment, direction, action, frame)
}

/// An entry preview scene for the graphics document's detail pane.
#[allow(clippy::too_many_arguments)]
pub fn entry_preview_scene(
    _project: &Project,
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
    direction: eostudio_render::Direction,
    npc_action: eostudio_render::NpcAction,
    character_action: eostudio_render::CharacterAction,
    frame: u8,
    effect_frame: u32,
) -> Option<Scene> {
    match gfx_lib::library_info(file)?.layout {
        gfx_lib::LibraryLayout::Sheets(SheetKind::Npc) => {
            Some(eostudio_render::ActorPreview::new(150, 150).npc_scene(
                i64::from(entry.id),
                direction,
                npc_action,
                frame,
                None,
                source,
            ))
        }
        gfx_lib::LibraryLayout::Sheets(SheetKind::MapItem) => {
            let mut scene = Scene::new();
            // Inventory icon on the left, ground graphic on a tile on the right.
            if let Some(icon) = eostudio_render::effects::inventory_icon(i64::from(entry.id))
                && let Some((w, h)) = source.size(icon.0)
            {
                scene.sprites.push(eostudio_render::Sprite {
                    src: icon.0,
                    src_rect: icon.1,
                    dst: (36 - w as i32 / 2, 48 - h as i32 / 2),
                    flip_x: false,
                    blend: eostudio_render::Blend::Keyed,
                });
            }
            let tile_anchor = (150, 48);
            scene
                .sprites
                .extend(eostudio_render::effects::ground_item_sprites(
                    source,
                    i64::from(entry.id),
                    1,
                    false,
                    tile_anchor,
                ));
            Some(scene)
        }
        gfx_lib::LibraryLayout::Sheets(SheetKind::Effect) => {
            Some(eostudio_render::effects::effect_preview_scene(
                i64::from(entry.id),
                effect_frame,
                220,
                200,
                source,
            ))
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
                file,
                kind,
                entry.id,
                direction,
                character_action,
                frame,
            ))
        }
        gfx_lib::LibraryLayout::OffsetResources { .. } => {
            let resource = entry.primary_resource(file)?;
            let rect = gfx_ids::spell_icon_frame_rect(0);
            let mut scene = Scene::new();
            scene.sprites.push(eostudio_render::Sprite {
                src: BitmapRef::new(25, resource),
                src_rect: Some(eostudio_render::IRect::new(
                    rect.x as i32,
                    rect.y as i32,
                    rect.width as i32,
                    rect.height as i32,
                )),
                dst: (20, 20),
                flip_x: false,
                blend: eostudio_render::Blend::Keyed,
            });
            Some(scene)
        }
        _ => {
            let resource = entry.primary_resource(file)?;
            let gfx = gfx_lib::library_number(file)? as u16;
            let bitmap = BitmapRef::new(gfx, resource);
            source.size(bitmap)?;
            let mut scene = Scene::new();
            scene.sprites.push(eostudio_render::Sprite {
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

/// Applies the client colour key (pure black and an optional extra pixel key)
/// and forces every other pixel opaque, matching the rasteriser, which ignores
/// the source alpha byte (`docs/rendering/actors.md` §0.1).
fn key_image_in_place(image: &mut Rgba8, pixel_key: Option<[u8; 3]>) {
    let pixel_key = pixel_key.filter(|color| *color != [0, 0, 0]);
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let keyed = (pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
            || pixel_key.is_some_and(|color| {
                pixel[0] == color[0] && pixel[1] == color[1] && pixel[2] == color[2]
            });
        if keyed {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            pixel[3] = 255;
        }
    }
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
    let Some((x, y, width, height)) = alpha_bounds(image) else {
        return Image::from_rgba(target, target, vec![0; (target * target * 4) as usize])
            .expect("transparent square");
    };
    let cropped = crop_rgba(image, x, y, width, height);
    scale_to_square(&cropped, target)
}

fn scale_to_square(image: &Rgba8, target: u32) -> Image {
    let sw = u64::from(image.width);
    let sh = u64::from(image.height);
    if sw == 0 || sh == 0 {
        return Image::from_rgba(target, target, vec![0; (target * target * 4) as usize])
            .expect("transparent square");
    }
    let target64 = u64::from(target);
    let (dw, dh) = if sw >= sh {
        let h = ((sh * target64 + sw / 2) / sw).clamp(1, target64);
        (target64, h)
    } else {
        let w = ((sw * target64 + sh / 2) / sh).clamp(1, target64);
        (w, target64)
    };
    let (dw, dh) = (dw as u32, dh as u32);
    let side = target as usize;
    let mut pixels = vec![0u8; side * side * 4];
    let ox = (target - dw) / 2;
    let oy = (target - dh) / 2;
    for y in 0..dh {
        let sy = ((u64::from(y) * 2 + 1) * sh / (u64::from(dh) * 2)) as u32;
        for x in 0..dw {
            let sx = ((u64::from(x) * 2 + 1) * sw / (u64::from(dw) * 2)) as u32;
            let from = ((sy * image.width + sx) * 4) as usize;
            let to = (((y + oy) * target + x + ox) * 4) as usize;
            if let (Some(src), Some(dst)) =
                (image.pixels.get(from..from + 4), pixels.get_mut(to..to + 4))
            {
                dst.copy_from_slice(src);
            }
        }
    }
    Image::from_rgba(target, target, pixels).expect("scaled thumbnail")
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
    let timing = effect_timing(u8::try_from(graphic - 1).ok()?)?;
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
