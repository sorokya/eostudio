//! Shared preview rendering helpers for graphics documents, pickers and item
//! previews (M4.5 F4).
//!
//! Renderer scenes clear to an opaque colour, while bevel icon lists and
//! pickers want transparent thumbnails. The helpers here rasterise a scene to
//! a small image and key pure black to transparent (the client's colour key),
//! then scale it with nearest-neighbour sampling into a square icon.

use bevel::Image;
use eostudio_core::gfx_ids;
use eostudio_core::gfx_lib::{self, GfxEntry, SheetKind};
use eostudio_core::project::Project;
use eostudio_render::effect_timing;
use eostudio_render::{BitmapRef, BitmapSource, Camera, Rgba8, Scene, rasterise};

use crate::bitmap_source::AppBitmapSource;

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

/// The default 32x32 thumbnail for one graphics library entry.
///
/// For paperdoll libraries the entry is composed on a default character of
/// the library's gender; for items the inventory icon is preferred; for
/// effects the first enabled/present layer is used.
pub fn entry_thumbnail(
    _project: &Project,
    source: &AppBitmapSource,
    file: &str,
    entry: &GfxEntry,
) -> Option<Image> {
    if let Some(kind) = gfx_lib::paperdoll_slot(file) {
        let scene = paperdoll_scene(
            file,
            kind,
            entry.id,
            eostudio_render::Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
        );
        return Some(scene_thumbnail(&scene, source, 150, 160, Some(32)));
    }
    let primary = entry.primary_resource(file)?;
    let gfx = gfx_lib::library_number(file)? as u16;
    match gfx_lib::library_info(file)?.layout {
        gfx_lib::LibraryLayout::OffsetResources { .. } => spell_icon_thumbnail(source, primary, 32),
        gfx_lib::LibraryLayout::Sheets(SheetKind::Effect) => {
            effect_thumbnail(source, i64::from(entry.id), primary, 32)
                .or_else(|| bitmap_thumbnail(source, BitmapRef::new(gfx, primary), None, Some(32)))
        }
        _ => bitmap_thumbnail(source, BitmapRef::new(gfx, primary), None, Some(32)),
    }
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
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    image
}

fn image_from_rgba8(image: &Rgba8) -> Image {
    Image::from_rgba(image.width, image.height, image.pixels.clone())
        .expect("RGBA8 pixels match the image dimensions")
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

/// The first frame crop of an effect layer bitmap, if the effect has one.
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
    let bitmap = BitmapRef::new(24, resource);
    let (w, h) = source.size(bitmap)?;
    let rect = gfx_ids::effect_frame_rect(w, h, u32::from(timing.frames), 0)?;
    bitmap_thumbnail(
        source,
        bitmap,
        Some((rect.x, rect.y, rect.width, rect.height)),
        Some(fit),
    )
}
