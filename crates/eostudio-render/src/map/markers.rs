//! Editor marker bitmaps: real entity graphics fitted inside one tile diamond.
//!
//! NPC spawn markers use the NPC's standing frame and item spawn markers use
//! the item's ground graphic. Each source bitmap is cropped to its visible
//! pixels (removing source-sheet padding) and nearest-neighbour scaled to fit
//! the 64x32 tile diamond, preserving aspect ratio. The fitted bitmap is
//! supplied through [`BitmapSource::fitted_marker`] under a reserved synthetic
//! resource id in [`EDITOR_MARKER_GFX`].

use crate::types::{BitmapRef, BitmapSource, Blend, Rgba8, Sprite};

use super::EDITOR_MARKER_GFX;
use super::projection::{TILE_HEIGHT, TILE_WIDTH};

/// First synthetic resource id used for fitted entity-marker bitmaps inside
/// [`EDITOR_MARKER_GFX`].
pub const FITTED_MARKER_BASE: u32 = 10_000;

/// Whether `reference` is a fitted entity-marker bitmap (gfx000 resource id at
/// or above [`FITTED_MARKER_BASE`]).
pub fn is_fitted_marker(reference: BitmapRef) -> bool {
    reference.gfx == EDITOR_MARKER_GFX && reference.id >= FITTED_MARKER_BASE
}

/// Target dimensions preserving `src_w × src_h`'s aspect ratio and fitting
/// inside `max_w × max_h` (at least 1 pixel on each axis).
pub fn fit_within(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (0, 0);
    }
    if u64::from(src_w) * u64::from(max_h) >= u64::from(src_h) * u64::from(max_w) {
        let w = max_w;
        let h = ((u64::from(src_h) * u64::from(max_w) * 2 + u64::from(src_w))
            / (u64::from(src_w) * 2))
            .clamp(1, u64::from(max_h));
        (w, h as u32)
    } else {
        let h = max_h;
        let w = ((u64::from(src_w) * u64::from(max_h) * 2 + u64::from(src_h))
            / (u64::from(src_h) * 2))
            .clamp(1, u64::from(max_w));
        (w as u32, h)
    }
}

/// Nearest-neighbour rescale of an RGBA image to `width × height`.
pub fn scale_nearest(image: &Rgba8, width: u32, height: u32) -> Rgba8 {
    if width == 0 || height == 0 {
        return Rgba8::filled(width, height, [0, 0, 0, 255]);
    }
    let mut out = Rgba8::filled(width, height, [0, 0, 0, 255]);
    let src_w = image.width.max(1);
    let src_h = image.height.max(1);
    for y in 0..height {
        let sy = (u64::from(y) * u64::from(src_h) / u64::from(height)) as u32;
        for x in 0..width {
            let sx = (u64::from(x) * u64::from(src_w) / u64::from(width)) as u32;
            if let Some(pixel) = image.pixel(sx.min(src_w - 1), sy.min(src_h - 1)) {
                out.set_pixel(x, y, [pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    out
}

/// Crops away pure-black/transparent padding, then scales the visible pixels
/// to fit `max_w × max_h` preserving aspect. Returns `None` when the source
/// has no visible pixels.
pub fn fitted_marker_image(image: &Rgba8, max_w: u32, max_h: u32) -> Option<Rgba8> {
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
            if pixel[3] == 0 || (pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0) {
                continue;
            }
            any = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !any || max_x < min_x || max_y < min_y {
        return None;
    }
    let width = max_x - min_x + 1;
    let height = max_y - min_y + 1;
    let mut cropped = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for y in 0..height {
        for x in 0..width {
            if let Some(pixel) = image.pixel(min_x + x, min_y + y) {
                cropped.set_pixel(x, y, [pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    let (target_w, target_h) = fit_within(width, height, max_w, max_h);
    if target_w == 0 || target_h == 0 {
        return None;
    }
    Some(scale_nearest(&cropped, target_w, target_h))
}

/// A marker sprite for the fitted `src` bitmap, centred on its tile diamond
/// whose top-left view-space origin is `tile_origin`.
pub fn marker_sprite(
    source: &dyn BitmapSource,
    src: BitmapRef,
    flip_x: bool,
    tile_origin: (i32, i32),
    blend: Blend,
) -> Option<Sprite> {
    let fitted = source.fitted_marker(src, TILE_WIDTH as u32, TILE_HEIGHT as u32)?;
    let (width, height) = source.size(fitted)?;
    let width = i32::try_from(width).unwrap_or(i32::MAX);
    let height = i32::try_from(height).unwrap_or(i32::MAX);
    let dst = (
        tile_origin.0 + (TILE_WIDTH - width) / 2,
        tile_origin.1 + (TILE_HEIGHT - height) / 2,
    );
    Some(Sprite {
        src: fitted,
        src_rect: None,
        dst,
        flip_x,
        blend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_preserves_aspect_and_never_exceeds_the_box() {
        assert_eq!(fit_within(20, 40, 64, 32), (16, 32));
        assert_eq!(fit_within(40, 20, 64, 32), (64, 32));
        assert_eq!(fit_within(24, 24, 64, 32), (32, 32));
        assert_eq!(fit_within(64, 32, 64, 32), (64, 32));
        assert_eq!(fit_within(0, 10, 64, 32), (0, 0));
    }

    #[test]
    fn fitted_marker_crops_black_padding_and_scales_nearest() {
        let mut image = Rgba8::filled(10, 10, [0, 0, 0, 255]);
        // A 2x4 visible strip inside padding.
        for y in 3..7 {
            for x in 4..6 {
                image.set_pixel(x, y, [255, 0, 0, 255]);
            }
        }
        let fitted = fitted_marker_image(&image, 64, 32).expect("fitted");
        assert_eq!((fitted.width, fitted.height), (16, 32));
        assert_eq!(fitted.pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(fitted.pixel(15, 31), Some([255, 0, 0, 255]));
    }
}
