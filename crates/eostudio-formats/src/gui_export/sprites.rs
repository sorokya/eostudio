//! Sprite cut-outs and sheets as deterministic PNGs.
//!
//! Cut-outs apply the sprite's black color key as real alpha transparency.
//! In `Parts` mode every state is a PNG of its own; a sprite with frames
//! becomes one horizontal strip of frames. In `Sheet` mode each used source
//! graphic is written once and the data keeps the rectangles into that sheet.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_egf::bitmap::{MAX_DIMENSION, Rgba8Image};
use eostudio_egf::png::encode_png;

use super::model::{ExportSprite, ExportSpriteCut, ExportTransparent, GuiExport, Pair, Rect};
use super::{GuiExportError, GuiPictures, SpriteImages};

fn safe_name(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        out = "sprite".to_owned();
    }
    out
}

fn checked_rect(rect: Rect, width: u32, height: u32, sprite: &str) -> Result<(), GuiExportError> {
    let [x, y, w, h] = rect;
    if w <= 0 || h <= 0 || x < 0 || y < 0 {
        return Err(GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: format!("cut-out rectangle [{x}, {y}, {w}, {h}] is empty or negative"),
        });
    }
    let x_ok = u64::try_from(x)
        .ok()
        .and_then(|x| x.checked_add(w as u64))
        .is_some_and(|right| right <= u64::from(width));
    let y_ok = u64::try_from(y)
        .ok()
        .and_then(|y| y.checked_add(h as u64))
        .is_some_and(|bottom| bottom <= u64::from(height));
    if !x_ok || !y_ok {
        return Err(GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: format!(
                "cut-out rectangle [{x}, {y}, {w}, {h}] lies outside the {}x{} graphic",
                width, height
            ),
        });
    }
    Ok(())
}

fn pixel_is_key(pixel: [u8; 4], transparent: ExportTransparent) -> bool {
    match transparent {
        ExportTransparent::None => false,
        ExportTransparent::Black => pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0,
    }
}

fn copy_pixel(
    source: &Rgba8Image,
    sx: u32,
    sy: u32,
    target: &mut Rgba8Image,
    tx: u32,
    ty: u32,
    transparent: ExportTransparent,
) {
    let source_at = ((sy as usize * source.width as usize) + sx as usize) * 4;
    let Some(src) = source.pixels.get(source_at..source_at + 4) else {
        return;
    };
    let pixel = [src[0], src[1], src[2], src[3]];
    let out = if pixel_is_key(pixel, transparent) {
        [0, 0, 0, 0]
    } else {
        pixel
    };
    let target_at = ((ty as usize * target.width as usize) + tx as usize) * 4;
    if let Some(dst) = target.pixels.get_mut(target_at..target_at + 4) {
        dst.copy_from_slice(&out);
    }
}

fn cut_single(source: &Rgba8Image, rect: Rect, transparent: ExportTransparent) -> Rgba8Image {
    let width = rect[2] as u32;
    let height = rect[3] as u32;
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        for x in 0..width {
            let sx = (rect[0] as u32) + x;
            let sy = (rect[1] as u32) + y;
            let source_at = ((sy as usize * source.width as usize) + sx as usize) * 4;
            let target_at = ((y as usize * width as usize) + x as usize) * 4;
            if let Some(src) = source.pixels.get(source_at..source_at + 4) {
                let pixel = [src[0], src[1], src[2], src[3]];
                let out = if pixel_is_key(pixel, transparent) {
                    [0, 0, 0, 0]
                } else {
                    pixel
                };
                if let Some(dst) = pixels.get_mut(target_at..target_at + 4) {
                    dst.copy_from_slice(&out);
                }
            }
        }
    }
    Rgba8Image {
        width,
        height,
        pixels,
    }
}

fn frame_rects(
    rect: Rect,
    frames: &super::model::ExportSpriteFrames,
    width: u32,
    height: u32,
    sprite: &str,
) -> Result<Vec<Rect>, GuiExportError> {
    let count = frames.count.max(1);
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        let index = i64::from(index);
        let step_x = i64::from(frames.step[0]).saturating_mul(index);
        let step_y = i64::from(frames.step[1]).saturating_mul(index);
        let x = i64::from(rect[0]).checked_add(step_x);
        let y = i64::from(rect[1]).checked_add(step_y);
        let Some((x, y)) = x.zip(y) else {
            return Err(GuiExportError::Sprite {
                sprite: sprite.to_owned(),
                message: "frame offset overflows".to_owned(),
            });
        };
        let x = i32::try_from(x).map_err(|_| GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: "frame offset overflows".to_owned(),
        })?;
        let y = i32::try_from(y).map_err(|_| GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: "frame offset overflows".to_owned(),
        })?;
        let frame = [x, y, rect[2], rect[3]];
        checked_rect(frame, width, height, sprite)?;
        out.push(frame);
    }
    Ok(out)
}

fn cut_strip(
    source: &Rgba8Image,
    frames_rects: &[Rect],
    transparent: ExportTransparent,
    sprite: &str,
) -> Result<Rgba8Image, GuiExportError> {
    let width = frames_rects[0][2] as u32;
    let height = frames_rects[0][3] as u32;
    let count = u32::try_from(frames_rects.len()).map_err(|_| GuiExportError::Sprite {
        sprite: sprite.to_owned(),
        message: "too many frames".to_owned(),
    })?;
    let strip_width = width
        .checked_mul(count)
        .ok_or_else(|| GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: "frame strip is too wide".to_owned(),
        })?;
    if strip_width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(GuiExportError::Sprite {
            sprite: sprite.to_owned(),
            message: format!(
                "frame strip {}x{} is larger than the {} pixel PNG limit",
                strip_width, height, MAX_DIMENSION
            ),
        });
    }
    let mut target = Rgba8Image {
        width: strip_width,
        height,
        pixels: vec![0u8; (strip_width as usize) * (height as usize) * 4],
    };
    for (index, rect) in frames_rects.iter().enumerate() {
        let offset_x = (index as u32) * width;
        for y in 0..height {
            for x in 0..width {
                copy_pixel(
                    source,
                    rect[0] as u32 + x,
                    rect[1] as u32 + y,
                    &mut target,
                    offset_x + x,
                    y,
                    transparent,
                );
            }
        }
    }
    let _ = sprite;
    Ok(target)
}

fn encode(image: &Rgba8Image, sprite: &str) -> Result<Vec<u8>, GuiExportError> {
    encode_png(image).map_err(|error| GuiExportError::SpriteEncode {
        sprite: sprite.to_owned(),
        message: error.to_string(),
    })
}

fn cut_rect_for_state(sprite: &ExportSprite, state: &str) -> Rect {
    if state == "normal" {
        sprite.rect
    } else {
        sprite.states.get(state).copied().unwrap_or(sprite.rect)
    }
}

fn cut_state_entry(
    cut: &mut ExportSpriteCut,
    image: String,
    rect: Rect,
    source_rect: Rect,
    frame_step: Pair,
    source_frame_step: Pair,
) {
    *cut = ExportSpriteCut {
        image: Some(image),
        rect,
        source_rect,
        frame_step,
        source_frame_step,
    };
}

struct OutputNames {
    used: BTreeSet<String>,
}

impl OutputNames {
    fn reserve(&mut self, path: String) -> Result<String, GuiExportError> {
        if !self.used.insert(path.clone()) {
            return Err(GuiExportError::SpriteNameCollision { name: path });
        }
        Ok(path)
    }
}

fn build_parts(
    model: &mut GuiExport,
    images: &SpriteImages,
    names: &mut OutputNames,
    missing_pictures: &mut usize,
) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let mut files = BTreeMap::new();
    for sprite in model.sprites.values_mut() {
        let Some(source) = images.get(&(sprite.file, sprite.graphic)) else {
            *missing_pictures += 1;
            continue;
        };
        let states: Vec<String> = sprite.cuts.keys().cloned().collect();
        for state in states {
            let source_rect = cut_rect_for_state(sprite, &state);
            if checked_rect(source_rect, source.width, source.height, &sprite.key).is_err() {
                *missing_pictures += 1;
                continue;
            }
            let stem = if state == "normal" {
                safe_name(&sprite.key)
            } else {
                format!("{}.{}", safe_name(&sprite.key), safe_name(&state))
            };
            let path = names.reserve(format!("sprites/{stem}.png"))?;
            let (image, image_rect, frame_step, source_frame_step) =
                if let Some(frames) = &sprite.frames {
                    let frame_rects = match frame_rects(
                        source_rect,
                        frames,
                        source.width,
                        source.height,
                        &sprite.key,
                    ) {
                        Ok(rects) => rects,
                        Err(_) => {
                            *missing_pictures += 1;
                            continue;
                        }
                    };
                    let strip = cut_strip(source, &frame_rects, sprite.transparent, &sprite.key)?;
                    let bytes = encode(&strip, &sprite.key)?;
                    files.insert(path.clone(), bytes);
                    (
                        path,
                        [0, 0, source_rect[2], source_rect[3]],
                        [source_rect[2], 0],
                        frames.step,
                    )
                } else {
                    let cut = cut_single(source, source_rect, sprite.transparent);
                    let bytes = encode(&cut, &sprite.key)?;
                    files.insert(path.clone(), bytes);
                    (path, [0, 0, source_rect[2], source_rect[3]], [0, 0], [0, 0])
                };
            if let Some(cut) = sprite.cuts.get_mut(&state) {
                cut_state_entry(
                    cut,
                    image,
                    image_rect,
                    source_rect,
                    frame_step,
                    source_frame_step,
                );
            }
        }
    }
    Ok(files)
}

fn build_sheets(
    model: &mut GuiExport,
    images: &SpriteImages,
    names: &mut OutputNames,
    missing_pictures: &mut usize,
) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let mut files = BTreeMap::new();
    // Group by source graphic and which transparency variants are needed.
    let mut groups: BTreeMap<(u32, u32), BTreeSet<ExportTransparent>> = BTreeMap::new();
    for sprite in model.sprites.values() {
        if images.contains_key(&(sprite.file, sprite.graphic)) {
            groups
                .entry((sprite.file, sprite.graphic))
                .or_default()
                .insert(sprite.transparent);
        } else {
            *missing_pictures += 1;
        }
    }
    let mut sheet_for: BTreeMap<(u32, u32, ExportTransparent), String> = BTreeMap::new();
    for ((file, graphic), transparents) in &groups {
        let source = match images.get(&(*file, *graphic)) {
            Some(image) => image,
            None => continue,
        };
        for transparent in transparents {
            let suffix = match transparent {
                ExportTransparent::Black => "",
                ExportTransparent::None if transparents.contains(&ExportTransparent::Black) => {
                    "-unkeyed"
                }
                ExportTransparent::None => "",
            };
            let path = names.reserve(format!("sprites/gfx{file:03}-{graphic}{suffix}.png"))?;
            let sheet = if *transparent == ExportTransparent::Black {
                let full = [0, 0, source.width as i32, source.height as i32];
                checked_rect(full, source.width, source.height, "sheet")?;
                cut_single(source, full, *transparent)
            } else {
                source.clone()
            };
            let bytes = encode(&sheet, &format!("gfx{file:03}#{graphic}"))?;
            files.insert(path.clone(), bytes);
            sheet_for.insert((*file, *graphic, *transparent), path);
        }
    }
    for sprite in model.sprites.values_mut() {
        let Some(source) = images.get(&(sprite.file, sprite.graphic)) else {
            continue;
        };
        let Some(sheet) = sheet_for
            .get(&(sprite.file, sprite.graphic, sprite.transparent))
            .cloned()
        else {
            continue;
        };
        let states: Vec<String> = sprite.cuts.keys().cloned().collect();
        for state in states {
            let source_rect = cut_rect_for_state(sprite, &state);
            if checked_rect(source_rect, source.width, source.height, &sprite.key).is_err() {
                *missing_pictures += 1;
                continue;
            }
            if let Some(frames) = &sprite.frames
                && frame_rects(
                    source_rect,
                    frames,
                    source.width,
                    source.height,
                    &sprite.key,
                )
                .is_err()
            {
                *missing_pictures += 1;
                continue;
            }
            let frame_step = sprite
                .frames
                .as_ref()
                .map(|frames| frames.step)
                .unwrap_or([0, 0]);
            if let Some(cut) = sprite.cuts.get_mut(&state) {
                cut_state_entry(
                    cut,
                    sheet.clone(),
                    source_rect,
                    source_rect,
                    frame_step,
                    frame_step,
                );
            }
        }
    }
    Ok(files)
}

/// Cuts the used sprites out of the supplied source graphics and fills the
/// `cuts` tables of the export model.
pub fn build_sprite_cuts(
    model: &mut GuiExport,
    images: &SpriteImages,
    pictures: GuiPictures,
    missing_pictures: &mut usize,
) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let mut names = OutputNames {
        used: BTreeSet::new(),
    };
    match pictures {
        GuiPictures::Parts => build_parts(model, images, &mut names, missing_pictures),
        GuiPictures::Sheet => build_sheets(model, images, &mut names, missing_pictures),
    }
}
