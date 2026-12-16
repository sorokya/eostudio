//! CPU reference rasteriser (M4 R1a).
//!
//! Draws a [`Scene`] in strict list order with the 0.3.29K client's exact
//! pixel rules: black colour key, alpha blend `d + (((s - d) * a) >> 8)` with
//! the client's signed difference arithmetic, half blend
//! `(d >> 1) + (s >> 1)`, integer zoom replication and source/destination
//! clipping (`docs/rendering/map.md` §5, `Gfx_alpha.cpp:2892-2918,3162-3185`,
//! `Gfx_game.cpp:410-429`).

use crate::types::{BitmapSource, Blend, Camera, Rgba8, Scene, Sprite};

/// What the rasteriser did with each sprite in the scene.
///
/// `sprites_drawn` counts sprites whose bitmap was found, even if clipping
/// left no visible pixels. `sprites_skipped` counts sprites skipped because
/// [`BitmapSource::size`] or [`BitmapSource::pixels`] returned `None` (a
/// missing or undecodable bitmap).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RasterStats {
    pub sprites_drawn: usize,
    pub sprites_skipped: usize,
}

enum SpriteOutcome {
    Drawn,
    Skipped,
}

/// Rasterises `scene` into a fresh `width` × `height` RGBA8 image.
pub fn rasterise(
    scene: &Scene,
    source: &dyn BitmapSource,
    width: u32,
    height: u32,
    camera: Camera,
) -> Rgba8 {
    rasterise_with_stats(scene, source, width, height, camera).0
}

/// Like [`rasterise`], but also returns sprite draw/skip counts.
pub fn rasterise_with_stats(
    scene: &Scene,
    source: &dyn BitmapSource,
    width: u32,
    height: u32,
    camera: Camera,
) -> (Rgba8, RasterStats) {
    let clear = scene.clear.unwrap_or([0, 0, 0]);
    let mut image = Rgba8::filled(width, height, [clear[0], clear[1], clear[2], 255]);
    let mut stats = RasterStats::default();
    for sprite in &scene.sprites {
        match draw_sprite(&mut image, sprite, source, camera) {
            SpriteOutcome::Drawn => stats.sprites_drawn += 1,
            SpriteOutcome::Skipped => stats.sprites_skipped += 1,
        }
    }
    (image, stats)
}

fn draw_sprite(
    image: &mut Rgba8,
    sprite: &Sprite,
    source: &dyn BitmapSource,
    camera: Camera,
) -> SpriteOutcome {
    if source.size(sprite.src).is_none() {
        return SpriteOutcome::Skipped;
    }
    let Some(src_image) = source.pixels(sprite.src) else {
        return SpriteOutcome::Skipped;
    };

    let src_w = i64::from(src_image.width);
    let src_h = i64::from(src_image.height);
    if src_w <= 0 || src_h <= 0 {
        return SpriteOutcome::Drawn;
    }

    let rect = sprite.src_rect.unwrap_or_else(|| {
        crate::types::IRect::new(0, 0, src_image.width as i32, src_image.height as i32)
    });
    let rect_x = i64::from(rect.x);
    let rect_y = i64::from(rect.y);
    let rect_w = i64::from(rect.width);
    let rect_h = i64::from(rect.height);
    if rect_w <= 0 || rect_h <= 0 {
        return SpriteOutcome::Drawn;
    }

    let zoom = i64::from(camera.zoom_factor());
    let view_w = i64::from(image.width);
    let view_h = i64::from(image.height);
    let screen_left = (i64::from(sprite.dst.0) - i64::from(camera.x)) * zoom;
    let screen_top = (i64::from(sprite.dst.1) - i64::from(camera.y)) * zoom;
    let screen_right = screen_left + rect_w * zoom;
    let screen_bottom = screen_top + rect_h * zoom;

    let clip_left = screen_left.max(0);
    let clip_top = screen_top.max(0);
    let clip_right = screen_right.min(view_w);
    let clip_bottom = screen_bottom.min(view_h);
    if clip_left >= clip_right || clip_top >= clip_bottom {
        return SpriteOutcome::Drawn;
    }

    // Local source-rect coordinates whose zoomed blocks intersect the view.
    let dx_start = ((clip_left - screen_left) / zoom).clamp(0, rect_w);
    let dx_end = (((clip_right - screen_left) + zoom - 1) / zoom).clamp(0, rect_w);
    let dy_start = ((clip_top - screen_top) / zoom).clamp(0, rect_h);
    let dy_end = (((clip_bottom - screen_top) + zoom - 1) / zoom).clamp(0, rect_h);
    if dx_start >= dx_end || dy_start >= dy_end {
        return SpriteOutcome::Drawn;
    }

    let src_pixels = &src_image.pixels;
    let dst_stride = image.row_stride();
    let blend = sprite.blend;
    // The hat layers are pixel-keyed on the source bitmap's (1, 32) pixel
    // (`docs/rendering/actors.md` §0.1, `K/Gfx_player.cpp:123-159`,
    // `K/Gfxtransfers.cpp:49-59`).
    let key = match blend {
        Blend::PixelKeyed if src_w > 1 && src_h > 32 => {
            let at = ((32 * src_w as usize) + 1) * 4;
            [src_pixels[at], src_pixels[at + 1], src_pixels[at + 2]]
        }
        Blend::PixelKeyed | Blend::Keyed | Blend::Alpha(_) | Blend::Half => [0, 0, 0],
    };

    let mut dy = dy_start;
    while dy < dy_end {
        let src_y = rect_y + dy;
        if src_y < 0 || src_y >= src_h {
            dy += 1;
            continue;
        }
        let block_top = screen_top + dy * zoom;
        let py0 = block_top.max(0);
        let py1 = (block_top + zoom).min(view_h);
        if py0 >= py1 {
            dy += 1;
            continue;
        }

        let mut dx = dx_start;
        while dx < dx_end {
            let local_x = if sprite.flip_x { rect_w - 1 - dx } else { dx };
            let src_x = rect_x + local_x;
            if src_x < 0 || src_x >= src_w {
                dx += 1;
                continue;
            }
            let src_at = ((src_y as usize) * (src_w as usize) + (src_x as usize)) * 4;
            let s0 = src_pixels[src_at];
            let s1 = src_pixels[src_at + 1];
            let s2 = src_pixels[src_at + 2];
            if s0 == key[0] && s1 == key[1] && s2 == key[2] {
                // Pure black is the colour key in the normal blend modes
                // (`Gfx_alpha.cpp:2904,3174`, `map.md` §5.1); `PixelKeyed`
                // skips the source (1, 32) colour instead.
                dx += 1;
                continue;
            }

            let block_left = screen_left + dx * zoom;
            let px0 = block_left.max(0);
            let px1 = (block_left + zoom).min(view_w);
            if px0 < px1 {
                let mut py = py0;
                while py < py1 {
                    let mut at = (py as usize) * dst_stride + (px0 as usize) * 4;
                    let end = (py as usize) * dst_stride + (px1 as usize) * 4;
                    while at < end {
                        apply_pixel(&mut image.pixels[at..at + 4], [s0, s1, s2], blend);
                        at += 4;
                    }
                    py += 1;
                }
            }
            dx += 1;
        }
        dy += 1;
    }
    SpriteOutcome::Drawn
}

#[inline]
fn apply_pixel(dst: &mut [u8], src: [u8; 3], blend: Blend) {
    match blend {
        Blend::Keyed | Blend::PixelKeyed => {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = 255;
        }
        Blend::Alpha(alpha) => {
            // Exact client formula from `Gfx_alpha.cpp:2892-2918`:
            // `D' = ((((S - D) * alpha) >> 8) + D) & mask` per channel.
            // The signed difference shifted arithmetically is
            // `floor((S - D) * alpha / 256)`, per `docs/rendering/map.md` §5.2.
            let alpha = i32::from(alpha);
            for channel in 0..3 {
                let d = i32::from(dst[channel]);
                let s = i32::from(src[channel]);
                let out = d + (((s - d) * alpha) >> 8);
                dst[channel] = out as u8;
            }
            dst[3] = 255;
        }
        Blend::Half => {
            // `((D & 0xFEFEFE) >> 1) + ((S & 0xFEFEFE) >> 1)` per channel
            // (`Gfx_alpha.cpp:3162-3185`, `map.md` §5.3).
            for channel in 0..3 {
                dst[channel] = (dst[channel] >> 1) + (src[channel] >> 1);
            }
            dst[3] = 255;
        }
    }
}
