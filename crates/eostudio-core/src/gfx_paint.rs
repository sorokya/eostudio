//! Painting operations on game bitmaps (Wave 3 paint canvas).
//!
//! Game art is stored as opaque RGBA pixels; the client draws a colour key as
//! transparent rather than using the alpha channel (`docs/rendering/actors.md`
//! §0.1). Pure black is the key except for the interface libraries (`gfx001`
//! and `gfx002`, drawn unkeyed) and hat sheets: the client draws hat layers
//! pixel-keyed, with transparent colour read from the bitmap's `(1, 32)` pixel
//! *instead of* pure black (`K/Gfx_player.cpp:123-159`,
//! `K/Gfxtransfers.cpp:49-59`, `docs/rendering/actors.md` §0.1). These helpers
//! work on the stored pixels, so saving writes the exact bytes the rest of the
//! studio already exports.

use eostudio_egf::bitmap::Rgba8Image;

use crate::gfx_lib::{self, SheetKind};

/// The client colour key of one bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintKey {
    /// Interface libraries: every pixel is opaque, black is paint.
    None,
    /// Pure black is transparent.
    Black,
    /// Hat layers: only this `(1, 32)` pixel colour is transparent; pure black
    /// stays opaque as it does in the client's `PixelKeyed` blit.
    Pixel([u8; 3]),
}

impl PaintKey {
    /// Derives the client colour key for a library and one of its bitmaps.
    pub fn for_file(file: &str, image: Option<&Rgba8Image>) -> Self {
        Self::for_resource(file, 0, image)
    }

    /// Like [`Self::for_file`] with the resource id, for the interface
    /// libraries whose colour key varies per resource.
    pub fn for_resource(file: &str, resource: u32, image: Option<&Rgba8Image>) -> Self {
        if !gfx_lib::resource_uses_black_key(file, resource) {
            return Self::None;
        }
        let is_hat =
            gfx_lib::library_info(file).and_then(|info| info.sheet_kind()) == Some(SheetKind::Hat);
        if is_hat
            && let Some(image) = image
            && let Some(pixel) = pixel_at(image, 1, 32)
        {
            return Self::Pixel([pixel[0], pixel[1], pixel[2]]);
        }
        Self::Black
    }

    /// Whether a stored pixel is drawn as transparent.
    pub fn is_transparent(self, pixel: [u8; 4]) -> bool {
        match self {
            Self::None => false,
            Self::Black => pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0,
            Self::Pixel(key) => pixel[0] == key[0] && pixel[1] == key[1] && pixel[2] == key[2],
        }
    }

    /// Whether a stored pixel is pure black on a pixel-keyed hat: when the
    /// layer is copied onto the character sheet it overwrites what is under
    /// it, and after the finished sheet is blitted with the black key it cuts
    /// a hole through the hair/skin to the map (`K/Gfx_player.cpp:53-83,
    /// 123-159`, `K/Gfx_global_sprites.cpp:1226-1300`).
    pub fn is_cutout(self, pixel: [u8; 4]) -> bool {
        match self {
            Self::Pixel(key) => key != [0, 0, 0] && pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0,
            Self::None | Self::Black => false,
        }
    }

    /// Whether this key distinguishes pure black cut-outs from the see-through
    /// key colour (pixel-keyed hat sheets).
    pub fn has_cutout(self) -> bool {
        matches!(self, Self::Pixel(key) if key != [0, 0, 0])
    }

    /// The stored pixel an eraser writes (transparent when keyed).
    pub fn erase_pixel(self) -> [u8; 4] {
        match self {
            Self::None | Self::Black => [0, 0, 0, 255],
            Self::Pixel(key) => [key[0], key[1], key[2], 255],
        }
    }

    /// Whether two stored pixels belong to the same fill region: both keyed
    /// transparent, or the same RGB colour (the client ignores alpha).
    pub fn matches(self, a: [u8; 4], b: [u8; 4]) -> bool {
        if self.is_transparent(a) && self.is_transparent(b) {
            return true;
        }
        a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
    }
}

/// What a painting tool writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintInk {
    Color([u8; 3]),
    Erase,
}

impl PaintInk {
    fn pixel(self, key: PaintKey) -> [u8; 4] {
        match self {
            Self::Color([r, g, b]) => [r, g, b, 255],
            Self::Erase => key.erase_pixel(),
        }
    }
}

/// The stored pixel at `(x, y)`, or `None` outside the bitmap.
pub fn pixel_at(image: &Rgba8Image, x: i32, y: i32) -> Option<[u8; 4]> {
    if x < 0 || y < 0 {
        return None;
    }
    let x = u32::try_from(x).ok()?;
    let y = u32::try_from(y).ok()?;
    if x >= image.width || y >= image.height {
        return None;
    }
    let at = ((y as usize * image.width as usize) + x as usize) * 4;
    image
        .pixels
        .get(at..at + 4)
        .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
}

fn set_pixel(image: &mut Rgba8Image, x: i32, y: i32, pixel: [u8; 4]) -> bool {
    if x < 0 || y < 0 {
        return false;
    }
    let Ok(x) = u32::try_from(x) else {
        return false;
    };
    let Ok(y) = u32::try_from(y) else {
        return false;
    };
    if x >= image.width || y >= image.height {
        return false;
    }
    let at = ((y as usize * image.width as usize) + x as usize) * 4;
    let Some(slot) = image.pixels.get_mut(at..at + 4) else {
        return false;
    };
    if slot == pixel {
        return false;
    }
    slot.copy_from_slice(&pixel);
    true
}

/// Paints one pixel with an opaque RGB colour.
pub fn paint_pixel(image: &mut Rgba8Image, x: i32, y: i32, color: [u8; 3]) -> bool {
    set_pixel(image, x, y, PaintInk::Color(color).pixel(PaintKey::Black))
}

/// Paints a square brush of `size` pixels centred on `(cx, cy)`, clipped to
/// the bitmap. Returns whether any pixel changed.
pub fn stamp(
    image: &mut Rgba8Image,
    cx: i32,
    cy: i32,
    size: u8,
    ink: PaintInk,
    key: PaintKey,
) -> bool {
    let size = i32::from(size.max(1));
    let offset = (size - 1) / 2;
    let pixel = ink.pixel(key);
    let mut changed = false;
    for y in cy - offset..cy - offset + size {
        for x in cx - offset..cx - offset + size {
            changed |= set_pixel(image, x, y, pixel);
        }
    }
    changed
}

/// Paints a continuous Bresenham stroke with a square brush.
pub fn stroke(
    image: &mut Rgba8Image,
    from: (i32, i32),
    to: (i32, i32),
    size: u8,
    ink: PaintInk,
    key: PaintKey,
) -> bool {
    let margin = i32::from(size.max(1)) + 1;
    let max_x = i32::try_from(image.width)
        .unwrap_or(i32::MAX)
        .saturating_sub(1);
    let max_y = i32::try_from(image.height)
        .unwrap_or(i32::MAX)
        .saturating_sub(1);
    let clamp = |(x, y): (i32, i32)| {
        (
            x.clamp(-margin, max_x + margin),
            y.clamp(-margin, max_y + margin),
        )
    };
    let (mut x, mut y) = clamp(from);
    let (to_x, to_y) = clamp(to);
    let dx = (to_x - x).abs();
    let dy = (to_y - y).abs();
    let sx = (to_x - x).signum();
    let sy = (to_y - y).signum();
    let mut error = dx - dy;
    let mut changed = false;
    loop {
        changed |= stamp(image, x, y, size, ink, key);
        if x == to_x && y == to_y {
            break;
        }
        let twice = error.saturating_mul(2);
        if twice > -dy {
            error -= dy;
            x += sx;
        }
        if twice < dx {
            error += dx;
            y += sy;
        }
    }
    changed
}

/// Four-connected flood fill from `(x, y)`. Contiguous pixels matching the
/// seed's colour (keyed transparent pixels count as one colour) are replaced
/// with `ink`. Returns whether anything changed.
pub fn flood_fill(image: &mut Rgba8Image, x: i32, y: i32, ink: PaintInk, key: PaintKey) -> bool {
    let Some(target) = pixel_at(image, x, y) else {
        return false;
    };
    let replacement = ink.pixel(key);
    if key.matches(target, replacement) {
        return false;
    }
    let width = i32::try_from(image.width).unwrap_or(0);
    let height = i32::try_from(image.height).unwrap_or(0);
    if width <= 0 || height <= 0 {
        return false;
    }
    let mut stack = vec![(x, y)];
    let mut changed = false;
    while let Some((sx, sy)) = stack.pop() {
        let Some(pixel) = pixel_at(image, sx, sy) else {
            continue;
        };
        if !key.matches(pixel, target) {
            continue;
        }
        let mut left = sx;
        while left > 0
            && pixel_at(image, left - 1, sy).is_some_and(|pixel| key.matches(pixel, target))
        {
            left -= 1;
        }
        let mut right = sx;
        while right + 1 < width
            && pixel_at(image, right + 1, sy).is_some_and(|pixel| key.matches(pixel, target))
        {
            right += 1;
        }
        for px in left..=right {
            changed |= set_pixel(image, px, sy, replacement);
        }
        for row in [sy - 1, sy + 1] {
            if row < 0 || row >= height {
                continue;
            }
            let mut px = left;
            while px <= right {
                if pixel_at(image, px, row).is_some_and(|pixel| key.matches(pixel, target)) {
                    stack.push((px, row));
                    while px <= right
                        && pixel_at(image, px, row).is_some_and(|pixel| key.matches(pixel, target))
                    {
                        px += 1;
                    }
                } else {
                    px += 1;
                }
            }
        }
    }
    changed
}

/// Fills the inclusive rectangle `(x0, y0)..=(x1, y1)` with `ink`, clipped to
/// the bitmap. Returns whether any pixel changed.
pub fn fill_rectangle(
    image: &mut Rgba8Image,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    ink: PaintInk,
    key: PaintKey,
) -> bool {
    let (left, right) = (x0.min(x1), x0.max(x1));
    let (top, bottom) = (y0.min(y1), y0.max(y1));
    let pixel = ink.pixel(key);
    let mut changed = false;
    for y in top..=bottom {
        for x in left..=right {
            changed |= set_pixel(image, x, y, pixel);
        }
    }
    changed
}

/// Draws a rectangle outline of `size` pixels between two corners, clipped to
/// the bitmap. Returns whether any pixel changed.
pub fn rectangle_outline(
    image: &mut Rgba8Image,
    start: (i32, i32),
    end: (i32, i32),
    size: u8,
    ink: PaintInk,
    key: PaintKey,
) -> bool {
    let (left, right) = (start.0.min(end.0), start.0.max(end.0));
    let (top, bottom) = (start.1.min(end.1), start.1.max(end.1));
    let mut changed = false;
    changed |= stroke(image, (left, top), (right, top), size, ink, key);
    changed |= stroke(image, (right, top), (right, bottom), size, ink, key);
    changed |= stroke(image, (right, bottom), (left, bottom), size, ink, key);
    changed |= stroke(image, (left, bottom), (left, top), size, ink, key);
    changed
}

/// Clears the rectangle `(x, y, width, height)` to the transparent key colour.
pub fn clear_rect(
    image: &mut Rgba8Image,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    key: PaintKey,
) -> bool {
    let pixel = key.erase_pixel();
    let mut changed = false;
    for dy in 0..i32::try_from(height).unwrap_or(0) {
        for dx in 0..i32::try_from(width).unwrap_or(0) {
            changed |= set_pixel(image, x + dx, y + dy, pixel);
        }
    }
    changed
}

/// Copies a rectangle out of a layer as a clipboard image: keyed transparent
/// pixels become alpha 0, opaque pixels keep their colour at alpha 255.
pub fn copy_rect(
    image: &Rgba8Image,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    key: PaintKey,
) -> Option<Rgba8Image> {
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for dy in 0..height as i32 {
        for dx in 0..width as i32 {
            let pixel = pixel_at(image, x + dx, y + dy)?;
            if key.is_transparent(pixel) {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                pixels.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    Some(Rgba8Image {
        width,
        height,
        pixels,
    })
}

/// Pastes a clipboard image (from [`copy_rect`]) onto a layer at `(x, y)`,
/// skipping alpha-0 pixels so underlying pixels stay visible. Returns whether
/// any pixel changed.
pub fn paste_clip(
    image: &mut Rgba8Image,
    x: i32,
    y: i32,
    clip: &Rgba8Image,
    _key: PaintKey,
) -> bool {
    let mut changed = false;
    for dy in 0..clip.height as i32 {
        for dx in 0..clip.width as i32 {
            let at = ((dy as usize * clip.width as usize) + dx as usize) * 4;
            let Some(pixel) = clip.pixels.get(at..at + 4) else {
                continue;
            };
            if pixel[3] == 0 {
                continue;
            }
            changed |= set_pixel(image, x + dx, y + dy, [pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    changed
}

/// Clears every pixel of a bitmap to the keyed transparent colour (opaque
/// black for unkeyed interface art).
pub fn clear_image(image: &mut Rgba8Image, key: PaintKey) -> bool {
    let pixel = key.erase_pixel();
    let mut changed = false;
    for chunk in image.pixels.as_chunks_mut::<4>().0 {
        if *chunk != pixel {
            chunk.copy_from_slice(&pixel);
            changed = true;
        }
    }
    changed
}

/// What the eyedropper found under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickedPixel {
    Outside,
    Transparent,
    Color([u8; 3]),
}

/// Reads the eyedropper colour at `(x, y)`.
pub fn pick_pixel(image: &Rgba8Image, x: i32, y: i32, key: PaintKey) -> PickedPixel {
    let Some(pixel) = pixel_at(image, x, y) else {
        return PickedPixel::Outside;
    };
    if key.is_transparent(pixel) {
        PickedPixel::Transparent
    } else {
        PickedPixel::Color([pixel[0], pixel[1], pixel[2]])
    }
}

/// Composites the visible layers in order onto a transparent canvas sized to
/// the largest visible layer, skipping keyed transparent pixels of upper
/// layers. Returns `None` when every layer is hidden.
pub fn composite_visible(layers: &[(&Rgba8Image, bool)], key: PaintKey) -> Option<Rgba8Image> {
    let visible: Vec<&Rgba8Image> = layers
        .iter()
        .filter(|(_, visible)| *visible)
        .map(|(image, _)| *image)
        .collect();
    if visible.is_empty() {
        return None;
    }
    let width = visible.iter().map(|image| image.width).max().unwrap_or(0);
    let height = visible.iter().map(|image| image.height).max().unwrap_or(0);
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut out = Rgba8Image::new(width, height, std::mem::take(&mut pixels)).ok()?;
    for layer in visible {
        for y in 0..layer.height {
            for x in 0..layer.width {
                let Some(pixel) = pixel_at(layer, x as i32, y as i32) else {
                    continue;
                };
                if key.is_transparent(pixel) {
                    continue;
                }
                let at = ((y as usize * width as usize) + x as usize) * 4;
                if let Some(slot) = out.pixels.get_mut(at..at + 4) {
                    slot.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, fill: [u8; 4]) -> Rgba8Image {
        Rgba8Image::new(width, height, fill.repeat((width * height) as usize)).expect("test image")
    }

    fn pixel(image: &Rgba8Image, x: i32, y: i32) -> [u8; 4] {
        pixel_at(image, x, y).expect("pixel in bounds")
    }

    #[test]
    fn pencil_brush_and_stroke_paint_expected_pixels() {
        let mut canvas = image(8, 8, [0, 0, 0, 255]);
        assert!(paint_pixel(&mut canvas, 2, 3, [200, 10, 20]));
        assert_eq!(pixel(&canvas, 2, 3), [200, 10, 20, 255]);
        assert!(
            !paint_pixel(&mut canvas, 2, 3, [200, 10, 20]),
            "repeat is a no-op"
        );
        assert!(!paint_pixel(&mut canvas, -1, 0, [1, 2, 3]));

        let mut canvas = image(8, 8, [0, 0, 0, 255]);
        let ink = PaintInk::Color([30, 180, 60]);
        assert!(stamp(&mut canvas, 4, 4, 3, ink, PaintKey::Black));
        assert_eq!(pixel(&canvas, 3, 3), [30, 180, 60, 255]);
        assert_eq!(pixel(&canvas, 5, 5), [30, 180, 60, 255]);
        assert_eq!(pixel(&canvas, 6, 4), [0, 0, 0, 255]);

        let mut canvas = image(8, 8, [0, 0, 0, 255]);
        assert!(stroke(&mut canvas, (0, 0), (4, 2), 1, ink, PaintKey::Black));
        for x in 0..=4 {
            let y = x / 2;
            assert_eq!(pixel(&canvas, x, y), [30, 180, 60, 255]);
        }
    }

    #[test]
    fn eraser_writes_the_key_colour_including_hat_keys() {
        let mut canvas = image(3, 3, [100, 100, 100, 255]);
        assert!(stamp(
            &mut canvas,
            1,
            1,
            1,
            PaintInk::Erase,
            PaintKey::Black
        ));
        assert_eq!(pixel(&canvas, 1, 1), [0, 0, 0, 255]);
        assert!(PaintKey::Black.is_transparent(pixel(&canvas, 1, 1)));

        let mut hat = image(3, 33, [10, 20, 30, 255]);
        hat.pixels[((32 * 3 + 1) * 4)..((32 * 3 + 1) * 4 + 4)].copy_from_slice(&[200, 0, 200, 255]);
        let key = PaintKey::for_file("gfx015", Some(&hat));
        assert_eq!(key, PaintKey::Pixel([200, 0, 200]));
        assert!(key.is_transparent([200, 0, 200, 255]));
        assert!(!key.is_transparent([0, 0, 0, 255]));
        assert!(stroke(&mut hat, (0, 1), (2, 1), 1, PaintInk::Erase, key));
        for x in 0..3 {
            assert_eq!(pixel(&hat, x, 1), [200, 0, 200, 255]);
            assert!(key.is_transparent(pixel(&hat, x, 1)));
        }
        assert_eq!(PaintKey::for_file("gfx002", Some(&hat)), PaintKey::None);
        assert!(!PaintKey::None.is_transparent([0, 0, 0, 255]));
    }

    #[test]
    fn flood_fill_respects_borders_and_transparent_regions() {
        let mut canvas = image(7, 7, [0, 0, 0, 255]);
        // A 3x3 red box around the centre (2,2)..(4,4) with a green centre.
        for y in 2..=4 {
            for x in 2..=4 {
                let color = if x == 3 && y == 3 {
                    [0, 255, 0]
                } else {
                    [255, 0, 0]
                };
                paint_pixel(&mut canvas, x, y, color);
            }
        }
        assert!(flood_fill(
            &mut canvas,
            3,
            3,
            PaintInk::Color([0, 0, 255]),
            PaintKey::Black
        ));
        assert_eq!(pixel(&canvas, 3, 3), [0, 0, 255, 255]);
        assert_eq!(pixel(&canvas, 2, 2), [255, 0, 0, 255]);
        assert_eq!(pixel(&canvas, 0, 0), [0, 0, 0, 255]);

        // Filling the transparent background with pink fills around the box only.
        assert!(flood_fill(
            &mut canvas,
            0,
            0,
            PaintInk::Color([255, 105, 180]),
            PaintKey::Black
        ));
        assert_eq!(pixel(&canvas, 0, 0), [255, 105, 180, 255]);
        assert_eq!(pixel(&canvas, 6, 6), [255, 105, 180, 255]);
        assert_eq!(pixel(&canvas, 2, 2), [255, 0, 0, 255]);
        // Filling with the same colour again is a no-op.
        assert!(!flood_fill(
            &mut canvas,
            0,
            0,
            PaintInk::Color([255, 105, 180]),
            PaintKey::Black
        ));
        // Erasing a region writes the key colour.
        assert!(flood_fill(
            &mut canvas,
            3,
            3,
            PaintInk::Erase,
            PaintKey::Black
        ));
        assert_eq!(pixel(&canvas, 3, 3), [0, 0, 0, 255]);
    }

    #[test]
    fn eyedropper_reads_colour_and_reports_transparency() {
        let mut canvas = image(4, 4, [0, 0, 0, 255]);
        paint_pixel(&mut canvas, 1, 2, [12, 34, 56]);
        assert_eq!(
            pick_pixel(&canvas, 1, 2, PaintKey::Black),
            PickedPixel::Color([12, 34, 56])
        );
        assert_eq!(
            pick_pixel(&canvas, 0, 0, PaintKey::Black),
            PickedPixel::Transparent
        );
        assert_eq!(
            pick_pixel(&canvas, 9, 9, PaintKey::Black),
            PickedPixel::Outside
        );
        assert_eq!(
            pick_pixel(&canvas, 0, 0, PaintKey::None),
            PickedPixel::Color([0, 0, 0])
        );
    }

    #[test]
    fn composite_skips_hidden_and_transparent_pixels() {
        let mut base = image(3, 2, [0, 0, 0, 255]);
        paint_pixel(&mut base, 0, 0, [255, 0, 0]);
        paint_pixel(&mut base, 1, 0, [0, 255, 0]);
        let mut overlay = image(2, 2, [0, 0, 0, 255]);
        paint_pixel(&mut overlay, 1, 0, [0, 0, 255]);
        paint_pixel(&mut overlay, 1, 1, [255, 255, 0]);

        let visible = composite_visible(&[(&base, true), (&overlay, true)], PaintKey::Black)
            .expect("visible composite");
        assert_eq!((visible.width, visible.height), (3, 2));
        assert_eq!(pixel(&visible, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&visible, 1, 0), [0, 0, 255, 255], "upper layer wins");
        assert_eq!(pixel(&visible, 1, 1), [255, 255, 0, 255]);
        assert_eq!(
            pixel(&visible, 2, 0),
            [0, 0, 0, 0],
            "untouched is transparent"
        );

        let hidden = composite_visible(&[(&base, true), (&overlay, false)], PaintKey::Black)
            .expect("one visible layer");
        assert_eq!(pixel(&hidden, 1, 0), [0, 255, 0, 255]);
        assert!(composite_visible(&[(&base, false), (&overlay, false)], PaintKey::Black).is_none());

        let mut cleared = base.clone();
        assert!(clear_image(&mut cleared, PaintKey::Black));
        assert!(
            cleared
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [0, 0, 0, 255])
        );
        assert!(!clear_image(&mut cleared, PaintKey::Black));
    }
}
