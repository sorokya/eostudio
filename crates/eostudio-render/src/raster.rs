//! CPU reference rasteriser (M4 R1a).
//!
//! Draws a [`Scene`] in strict list order with the 0.3.29K client's exact
//! pixel rules: black colour key, alpha blend `d + (((s - d) * a) >> 8)` with
//! the client's signed difference arithmetic, half blend
//! `(d >> 1) + (s >> 1)`, integer zoom replication and source/destination
//! clipping (`docs/rendering/map.md` §5, `Gfx_alpha.cpp:2892-2918,3162-3185`,
//! `Gfx_game.cpp:410-429`).
//!
//! Performance: bitmaps are prepared once per `rasterise` call (cached by
//! [`BitmapRef`]) into per-row opaque spans and a copy with opaque alpha, and
//! the inner loops work on clipped row slices instead of checking bounds per
//! pixel. The results are identical to the straightforward reference loops.

use std::collections::HashMap;

use crate::types::{BitmapRef, BitmapSource, Blend, Camera, IRect, Rgba8, Scene, Sprite};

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

/// A bitmap prepared for fast blitting: the source rows split into runs of
/// non-black (non-keyed) pixels, plus a copy with every alpha byte forced to
/// 255 (the client ignores source alpha and always writes opaque pixels).
struct PreparedBitmap {
    /// RGBA pixels with alpha forced to 255.
    opaque: Vec<u8>,
    /// For each source row, the range of [`Self::spans`] belonging to it.
    row_spans: Vec<std::ops::Range<usize>>,
    /// Non-black pixel runs `(start_x, end_x)` inclusive-start/exclusive-end.
    spans: Vec<(u32, u32)>,
    width: u32,
    height: u32,
}

impl PreparedBitmap {
    fn prepare(image: &Rgba8) -> Self {
        let width = image.width;
        let height = image.height;
        let pixels = &image.pixels;
        let mut opaque = vec![0u8; pixels.len()];
        let mut spans = Vec::new();
        let mut row_spans = Vec::with_capacity(height as usize);

        for y in 0..height as usize {
            let row_start = y * width as usize * 4;
            let row_end = row_start + width as usize * 4;
            let row = &pixels[row_start..row_end];
            let out_row = &mut opaque[row_start..row_end];
            let span_start = spans.len();
            let mut run_start: Option<u32> = None;
            for x in 0..width as usize {
                let at = x * 4;
                let r = row[at];
                let g = row[at + 1];
                let b = row[at + 2];
                out_row[at] = r;
                out_row[at + 1] = g;
                out_row[at + 2] = b;
                out_row[at + 3] = 255;
                let non_black = (r | g | b) != 0;
                match (non_black, run_start) {
                    (true, None) => run_start = Some(x as u32),
                    (false, Some(start)) => {
                        spans.push((start, x as u32));
                        run_start = None;
                    }
                    _ => {}
                }
            }
            if let Some(start) = run_start {
                spans.push((start, width));
            }
            row_spans.push(span_start..spans.len());
        }

        Self {
            opaque,
            row_spans,
            spans,
            width,
            height,
        }
    }

    fn row_spans(&self, y: usize) -> &[(u32, u32)] {
        let range = self.row_spans[y].clone();
        &self.spans[range]
    }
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
    let mut cache: HashMap<BitmapRef, Option<PreparedBitmap>> = HashMap::new();
    for sprite in &scene.sprites {
        let prepared = cache.entry(sprite.src).or_insert_with(|| {
            source.size(sprite.src)?;
            let image = source.pixels(sprite.src)?;
            Some(PreparedBitmap::prepare(&image))
        });
        let Some(prepared) = prepared.as_ref() else {
            stats.sprites_skipped += 1;
            continue;
        };
        draw_sprite(&mut image, sprite, prepared, camera);
        stats.sprites_drawn += 1;
    }
    (image, stats)
}

fn draw_sprite(image: &mut Rgba8, sprite: &Sprite, prepared: &PreparedBitmap, camera: Camera) {
    let src_w = i64::from(prepared.width);
    let src_h = i64::from(prepared.height);
    if src_w <= 0 || src_h <= 0 {
        return;
    }

    let rect = sprite
        .src_rect
        .unwrap_or_else(|| IRect::new(0, 0, prepared.width as i32, prepared.height as i32));
    let rect_x = i64::from(rect.x);
    let rect_y = i64::from(rect.y);
    let rect_w = i64::from(rect.width);
    let rect_h = i64::from(rect.height);
    if rect_w <= 0 || rect_h <= 0 {
        return;
    }

    let zoom = i64::from(camera.zoom_factor());
    let view_w = i64::from(image.width);
    let view_h = i64::from(image.height);
    let screen_left = (i64::from(sprite.dst.0) - i64::from(camera.x)) * zoom;
    let screen_top = (i64::from(sprite.dst.1) - i64::from(camera.y)) * zoom;
    let screen_right = screen_left + rect_w * zoom;
    let screen_bottom = screen_top + rect_h * zoom;

    // Skip fully clipped sprites before touching any pixels.
    let clip_left = screen_left.max(0);
    let clip_top = screen_top.max(0);
    let clip_right = screen_right.min(view_w);
    let clip_bottom = screen_bottom.min(view_h);
    if clip_left >= clip_right || clip_top >= clip_bottom {
        return;
    }

    // Local source-rect coordinates whose zoomed blocks intersect the view.
    let dx_start = ((clip_left - screen_left) / zoom).clamp(0, rect_w);
    let dx_end = (((clip_right - screen_left) + zoom - 1) / zoom).clamp(0, rect_w);
    let dy_start = ((clip_top - screen_top) / zoom).clamp(0, rect_h);
    let dy_end = (((clip_bottom - screen_top) + zoom - 1) / zoom).clamp(0, rect_h);
    if dx_start >= dx_end || dy_start >= dy_end {
        return;
    }

    if zoom == 1 {
        draw_zoom1(
            image,
            sprite,
            prepared,
            rect_x,
            rect_y,
            rect_w,
            src_w,
            src_h,
            screen_left,
            screen_top,
            dx_start,
            dx_end,
            dy_start,
            dy_end,
            view_h,
        );
    } else {
        draw_zoom2(
            image,
            sprite,
            prepared,
            rect_x,
            rect_y,
            rect_w,
            src_w,
            src_h,
            screen_left,
            screen_top,
            dx_start,
            dx_end,
            dy_start,
            dy_end,
            view_w,
            view_h,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_zoom1(
    image: &mut Rgba8,
    sprite: &Sprite,
    prepared: &PreparedBitmap,
    rect_x: i64,
    rect_y: i64,
    rect_w: i64,
    src_w: i64,
    src_h: i64,
    screen_left: i64,
    screen_top: i64,
    dx_start: i64,
    dx_end: i64,
    dy_start: i64,
    dy_end: i64,
    view_h: i64,
) {
    let flip = sprite.flip_x;
    let blend = sprite.blend;
    let dst_stride = image.row_stride();
    let opaque = &prepared.opaque;

    // Source columns visible after destination clipping and bitmap bounds.
    let (sx_lo, sx_hi) = if flip {
        (
            (rect_x + rect_w - dx_end).max(0),
            (rect_x + rect_w - dx_start).min(src_w),
        )
    } else {
        ((rect_x + dx_start).max(0), (rect_x + dx_end).min(src_w))
    };
    if sx_lo >= sx_hi {
        return;
    }

    let mut dy = dy_start;
    while dy < dy_end {
        let src_y = rect_y + dy;
        let py = screen_top + dy;
        if src_y >= 0 && src_y < src_h && py >= 0 && py < view_h {
            let row_start = py as usize * dst_stride;
            let src_row_start = src_y as usize * prepared.width as usize * 4;
            for &(span_start, span_end) in prepared.row_spans(src_y as usize) {
                let start = i64::from(span_start).max(sx_lo);
                let end = i64::from(span_end).min(sx_hi);
                if start >= end {
                    continue;
                }
                let count = (end - start) as usize;
                let dest_x = if flip {
                    screen_left + rect_x + rect_w - end
                } else {
                    screen_left + start - rect_x
                };
                let src_offset = src_row_start + start as usize * 4;
                let dst_x0 = dest_x as usize;
                let dst_off = row_start + dst_x0 * 4;
                let dst = &mut image.pixels[dst_off..dst_off + count * 4];
                let src = &opaque[src_offset..src_offset + count * 4];
                blend_row(dst, src, blend, flip);
            }
        }
        dy += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_zoom2(
    image: &mut Rgba8,
    sprite: &Sprite,
    prepared: &PreparedBitmap,
    rect_x: i64,
    rect_y: i64,
    rect_w: i64,
    src_w: i64,
    src_h: i64,
    screen_left: i64,
    screen_top: i64,
    dx_start: i64,
    dx_end: i64,
    dy_start: i64,
    dy_end: i64,
    view_w: i64,
    view_h: i64,
) {
    let flip = sprite.flip_x;
    let blend = sprite.blend;
    let dst_stride = image.row_stride();
    let opaque_pixels = prepared.opaque.as_chunks::<4>().0;

    let (sx_lo, sx_hi) = if flip {
        (
            (rect_x + rect_w - dx_end).max(0),
            (rect_x + rect_w - dx_start).min(src_w),
        )
    } else {
        ((rect_x + dx_start).max(0), (rect_x + dx_end).min(src_w))
    };
    if sx_lo >= sx_hi {
        return;
    }

    let mut dy = dy_start;
    while dy < dy_end {
        let src_y = rect_y + dy;
        if src_y < 0 || src_y >= src_h {
            dy += 1;
            continue;
        }
        let block_top = screen_top + dy * 2;
        let py0 = block_top.max(0);
        let py1 = (block_top + 2).min(view_h);
        if py0 >= py1 {
            dy += 1;
            continue;
        }
        for &(span_start, span_end) in prepared.row_spans(src_y as usize) {
            let start = i64::from(span_start).max(sx_lo);
            let end = i64::from(span_end).min(sx_hi);
            if start >= end {
                continue;
            }
            for sx in start..end {
                let local_x = if flip {
                    rect_x + rect_w - 1 - sx
                } else {
                    sx - rect_x
                };
                let block_left = screen_left + local_x * 2;
                let px0 = block_left.max(0);
                let px1 = (block_left + 2).min(view_w);
                if px0 >= px1 {
                    continue;
                }
                let src_pixel =
                    &opaque_pixels[src_y as usize * prepared.width as usize + sx as usize];
                let mut py = py0;
                while py < py1 {
                    let row_start = py as usize * dst_stride;
                    let row = &mut image.pixels[row_start..row_start + dst_stride];
                    let dst_pixels = row.as_chunks_mut::<4>().0;
                    for dst_pixel in dst_pixels.iter_mut().take(px1 as usize).skip(px0 as usize) {
                        apply_pixel(dst_pixel, src_pixel, blend);
                    }
                    py += 1;
                }
            }
        }
        dy += 1;
    }
}

/// Applies one row of clipped opaque source pixels (`src` is 4 bytes per
/// pixel, alpha normalized to 255) to `dst`.
fn blend_row(dst: &mut [u8], src: &[u8], blend: Blend, flip: bool) {
    let dst_pixels = dst.as_chunks_mut::<4>().0;
    let src_pixels = src.as_chunks::<4>().0;
    match blend {
        Blend::Keyed => {
            if !flip {
                dst.copy_from_slice(src);
            } else {
                for (d, s) in dst_pixels.iter_mut().zip(src_pixels.iter().rev()) {
                    d.copy_from_slice(s);
                }
            }
        }
        Blend::Alpha(alpha) => {
            let alpha = i32::from(alpha);
            if !flip {
                for (d, s) in dst_pixels.iter_mut().zip(src_pixels.iter()) {
                    apply_alpha(d, s, alpha);
                }
            } else {
                for (d, s) in dst_pixels.iter_mut().zip(src_pixels.iter().rev()) {
                    apply_alpha(d, s, alpha);
                }
            }
        }
        Blend::Half => {
            if !flip {
                for (d, s) in dst_pixels.iter_mut().zip(src_pixels.iter()) {
                    apply_half(d, s);
                }
            } else {
                for (d, s) in dst_pixels.iter_mut().zip(src_pixels.iter().rev()) {
                    apply_half(d, s);
                }
            }
        }
    }
}

#[inline(always)]
fn apply_alpha(dst: &mut [u8; 4], src: &[u8; 4], alpha: i32) {
    // Exact client formula from `Gfx_alpha.cpp:2892-2918`:
    // `D' = ((((S - D) * alpha) >> 8) + D) & mask` per channel.
    // The signed difference shifted arithmetically is
    // `floor((S - D) * alpha / 256)`, per `docs/rendering/map.md` §5.2.
    dst[0] = (i32::from(dst[0]) + (((i32::from(src[0]) - i32::from(dst[0])) * alpha) >> 8)) as u8;
    dst[1] = (i32::from(dst[1]) + (((i32::from(src[1]) - i32::from(dst[1])) * alpha) >> 8)) as u8;
    dst[2] = (i32::from(dst[2]) + (((i32::from(src[2]) - i32::from(dst[2])) * alpha) >> 8)) as u8;
    dst[3] = 255;
}

#[inline(always)]
fn apply_half(dst: &mut [u8; 4], src: &[u8; 4]) {
    // `((D & 0xFEFEFE) >> 1) + ((S & 0xFEFEFE) >> 1)` per channel
    // (`Gfx_alpha.cpp:3162-3185`, `map.md` §5.3).
    dst[0] = (dst[0] >> 1) + (src[0] >> 1);
    dst[1] = (dst[1] >> 1) + (src[1] >> 1);
    dst[2] = (dst[2] >> 1) + (src[2] >> 1);
    dst[3] = 255;
}

#[inline]
fn apply_pixel(dst: &mut [u8; 4], src: &[u8; 4], blend: Blend) {
    match blend {
        Blend::Keyed => {
            dst.copy_from_slice(src);
        }
        Blend::Alpha(alpha) => apply_alpha(dst, src, i32::from(alpha)),
        Blend::Half => apply_half(dst, src),
    }
}
