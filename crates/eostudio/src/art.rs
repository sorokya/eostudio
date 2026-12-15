//! Original 16×16 toolbar and application art, drawn from primitives in code.
//!
//! No icon or logo is copied from any product: the shapes are deliberately plain symbols
//! (a folder, a floppy disk, arrows and a small data grid) that only need to read at a
//! glance in a 16 px slot.

use bevel::{Color, Image, ImageList};

/// Indices into the shared image list.
pub mod icon {
    pub const OPEN: usize = 0;
    pub const SAVE: usize = 1;
    pub const UNDO: usize = 2;
    pub const REDO: usize = 3;
}

const CLEAR: Color = Color::new(0, 0, 0, 0);
const INK: Color = Color::rgb(0x202020);
const WHITE: Color = Color::rgb(0xffffff);
const GRAY: Color = Color::rgb(0x808080);
const LIGHT_GRAY: Color = Color::rgb(0xd8d8d8);
const FOLDER: Color = Color::rgb(0xe0b040);
const FOLDER_LIGHT: Color = Color::rgb(0xf6d878);
const FOLDER_DARK: Color = Color::rgb(0x9a6c18);
const FLOPPY: Color = Color::rgb(0x3a5f9e);
const FLOPPY_LIGHT: Color = Color::rgb(0x7fa4dc);
const ARROW: Color = Color::rgb(0x2050a0);
const ARROW_LIGHT: Color = Color::rgb(0x6fa0e8);
const CAPTION: Color = Color::rgb(0x2a5fa8);
const CAPTION_LIGHT: Color = Color::rgb(0x7fb4e8);
const GREEN: Color = Color::rgb(0x3f8a3f);
const GOLD: Color = Color::rgb(0xd8b048);
const RED: Color = Color::rgb(0xb03030);

/// A fixed-size RGBA scratch image.
struct Bitmap {
    width: i32,
    height: i32,
    pixels: Vec<Color>,
}

impl Bitmap {
    fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            pixels: vec![CLEAR; (width * height) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, color: Color) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            self.pixels[(y * self.width + x) as usize] = color;
        }
    }

    fn fill(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        for py in y..y + height {
            for px in x..x + width {
                self.set(px, py, color);
            }
        }
    }

    fn frame(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        self.fill(x, y, width, 1, color);
        self.fill(x, y + height - 1, width, 1, color);
        self.fill(x, y, 1, height, color);
        self.fill(x + width - 1, y, 1, height, color);
    }

    fn image(self) -> Image {
        let mut rgba = Vec::with_capacity((self.width * self.height * 4) as usize);
        for pixel in self.pixels {
            rgba.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
        }
        Image::from_rgba(self.width as u32, self.height as u32, rgba)
            .expect("static glyph dimensions are valid")
    }
}

fn open() -> Bitmap {
    let mut b = Bitmap::new(16, 16);
    // Back tab and body of a folder, with a lighter top edge.
    b.fill(2, 3, 5, 2, FOLDER);
    b.frame(2, 3, 5, 2, FOLDER_DARK);
    b.fill(1, 5, 13, 8, FOLDER);
    b.frame(1, 5, 13, 8, FOLDER_DARK);
    b.fill(2, 6, 11, 1, FOLDER_LIGHT);
    b.fill(2, 7, 11, 1, FOLDER_LIGHT);
    // A pale paper peeking out.
    b.fill(4, 2, 8, 4, WHITE);
    b.frame(4, 2, 8, 4, GRAY);
    b
}

fn save() -> Bitmap {
    let mut b = Bitmap::new(16, 16);
    b.fill(2, 1, 12, 14, FLOPPY);
    b.frame(2, 1, 12, 14, INK);
    b.fill(3, 2, 10, 1, FLOPPY_LIGHT);
    // Metal shutter at the top.
    b.fill(5, 2, 6, 4, LIGHT_GRAY);
    b.frame(5, 2, 6, 4, GRAY);
    b.fill(8, 3, 2, 2, INK);
    // White label with two lines.
    b.fill(4, 8, 8, 6, WHITE);
    b.frame(4, 8, 8, 6, GRAY);
    b.fill(5, 10, 6, 1, GRAY);
    b.fill(5, 12, 5, 1, GRAY);
    b
}

fn arrow(right: bool) -> Bitmap {
    let mut b = Bitmap::new(16, 16);
    let mut draw = |x: i32, y: i32, color: Color| {
        let px = if right { 15 - x } else { x };
        b.set(px, y, color);
    };
    // A left-pointing arrow: shaft plus stepped head.
    for x in 5..14 {
        for y in 7..10 {
            draw(x, y, ARROW);
        }
    }
    for step in 0..4 {
        for y in (4 + step)..=(9 - step) {
            draw(4 - step + 1, y, ARROW);
        }
    }
    // A light highlight along the top of the shaft and head.
    for x in 6..13 {
        draw(x, 7, ARROW_LIGHT);
    }
    for x in 2..4 {
        draw(x, 6, ARROW_LIGHT);
    }
    b
}

/// The shared image list for the toolbar and menu items.
pub fn images() -> ImageList {
    let mut list = ImageList::new(16, 16);
    list.add(&open().image());
    list.add(&save().image());
    list.add(&arrow(false).image());
    list.add(&arrow(true).image());
    list
}

/// A 12×12 down-pointing arrow for drop buttons.
pub fn drop_arrow() -> Image {
    let mut b = Bitmap::new(12, 12);
    for (row, width) in [(3, 8), (4, 8), (5, 6), (6, 6), (7, 4), (8, 2)] {
        let x = (12 - width) / 2;
        b.fill(x, row, width, 1, INK);
    }
    b.image()
}

/// A small application icon: a window with a blue caption and four data cells.
pub fn app_icon() -> Image {
    let mut b = Bitmap::new(16, 16);
    b.fill(1, 2, 14, 12, WHITE);
    b.fill(1, 2, 14, 3, CAPTION);
    b.fill(2, 3, 12, 1, CAPTION_LIGHT);
    b.frame(1, 2, 14, 12, INK);
    b.fill(3, 7, 4, 2, GREEN);
    b.fill(8, 7, 4, 2, GOLD);
    b.fill(3, 10, 4, 2, RED);
    b.fill(8, 10, 4, 2, CAPTION);
    b.image()
}
