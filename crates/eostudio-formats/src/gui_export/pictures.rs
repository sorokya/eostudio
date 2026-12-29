//! Sample game picture PNGs: item icons and map pictures, spell/skill icon
//! frames, NPC first frames and rendered sample figures.
//!
//! Game pictures follow the client's resource formulas
//! (`eostudio-core/src/gfx_ids.rs`):
//! - item window/inventory picture: `gfx023` resource `2 * n + 102`
//!   (`Gfx_mapitems.cpp:123`, request with zero-based graphic id);
//! - item map/ground picture: `gfx023` resource `2 * n + 101`
//!   (`Gfx_mapitems.cpp:83`; hotkey item type 2 requests this one);
//! - spell/skill icon: `gfx025` resource `n + 100`, two 34x32 frames side by
//!   side (`Gfx_icon.cpp:32-43`);
//! - NPC first standing frame: `gfx021` resource `40 * n + 61`
//!   (`Gfx_mapnpcs.cpp:243`, `Gfx_ids.rs:122-136`).
//!
//! Every game library is black color keyed; pure black pixels become alpha 0.

use std::collections::BTreeMap;

use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;

use super::model::{ExportPicture, ExportTheme, GuiExport};
use super::{GuiExportError, SpriteImages};

/// Pre-rendered sample figure pictures keyed by the figure value key.
pub type FigureImages = BTreeMap<String, Rgba8Image>;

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
        out = "picture".to_owned();
    }
    out
}

fn key_black(image: &Rgba8Image) -> Rgba8Image {
    let mut pixels = image.pixels.clone();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        }
    }
    Rgba8Image {
        width: image.width,
        height: image.height,
        pixels,
    }
}

fn encode(image: &Rgba8Image, picture: &ExportPicture) -> Result<Vec<u8>, GuiExportError> {
    encode_png(image).map_err(|error| GuiExportError::SpriteEncode {
        sprite: picture.key.clone(),
        message: error.to_string(),
    })
}

/// Writes every available sample picture PNG under `pictures/` and fills the
/// `image`, `rect` and `frame_step` fields of the export model.
pub fn build_picture_files(
    model: &mut GuiExport,
    images: &SpriteImages,
    figures: &FigureImages,
    missing_pictures: &mut usize,
) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let GuiExport {
        theme, pictures, ..
    } = model;
    build_picture_files_for(theme, pictures, images, figures, missing_pictures)
}

/// Writes the PNG files for `pictures` using `theme.picture_kind` rules.
pub fn build_picture_files_for(
    theme: &ExportTheme,
    pictures: &mut BTreeMap<String, ExportPicture>,
    images: &SpriteImages,
    figures: &FigureImages,
    missing_pictures: &mut usize,
) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let mut files = BTreeMap::new();
    let keys: Vec<String> = pictures.keys().cloned().collect();
    for key in keys {
        let Some(picture) = pictures.get(&key) else {
            continue;
        };
        let source = if picture.kind == "figure" {
            picture
                .value
                .as_deref()
                .and_then(|value| figures.get(value))
                .cloned()
        } else {
            let Some(file) = picture.file else {
                *missing_pictures += 1;
                continue;
            };
            let Some(resource) = picture.resource else {
                *missing_pictures += 1;
                continue;
            };
            images.get(&(file, resource)).map(key_black)
        };
        let Some(source) = source else {
            *missing_pictures += 1;
            continue;
        };
        if source.width == 0 || source.height == 0 {
            *missing_pictures += 1;
            continue;
        }
        if picture.kind == "figure" {
            let path = format!("pictures/{}.png", safe_name(&picture.key));
            let bytes = encode(&source, picture)?;
            files.insert(path.clone(), bytes);
            if let Some(picture) = pictures.get_mut(&key) {
                picture.image = Some(path);
                picture.rect = [0, 0, source.width as i32, source.height as i32];
                picture.frame_step = [0, 0];
                picture.frame_count = 1;
            }
            continue;
        }
        let rule = theme.picture_kind.get(&picture.kind).cloned();
        let (rect, frame_step, frame_count) = match rule {
            Some(rule) => {
                let base = rule
                    .crop
                    .unwrap_or([0, 0, source.width as i32, source.height as i32]);
                let frames = rule.frames.max(1);
                let frame_step = if frames > 1 {
                    let width = rule
                        .frame_width
                        .or_else(|| rule.crop.map(|crop| crop[2]))
                        .unwrap_or(base[2]);
                    [width, 0]
                } else {
                    [0, 0]
                };
                (base, frame_step, frames)
            }
            None => {
                let frames = picture.frame_count.max(1);
                let frame_width = if frames > 1 && source.width % frames == 0 {
                    source.width / frames
                } else {
                    source.width
                };
                let frame_step = if frames > 1 {
                    [frame_width as i32, 0]
                } else {
                    [0, 0]
                };
                (
                    [0, 0, frame_width as i32, source.height as i32],
                    frame_step,
                    frames,
                )
            }
        };
        let path = format!("pictures/{}.png", safe_name(&picture.key));
        let bytes = encode(&source, picture)?;
        files.insert(path.clone(), bytes);
        if let Some(picture) = pictures.get_mut(&key) {
            picture.image = Some(path);
            picture.rect = rect;
            picture.frame_step = frame_step;
            picture.frame_count = frame_count;
        }
    }
    Ok(files)
}
