//! Map editing tools and the shared 5×5 Brush/Eraser shape (M7 D26, D33).

/// A map editing tool selected in the document toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Brush,
    Eraser,
    Fill,
    EyeDropper,
    Select,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::EyeDropper,
        Tool::Select,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::Fill => "Fill Bucket",
            Self::EyeDropper => "Eye Dropper",
            Self::Select => "Select",
        }
    }

    /// Toolbar caption with its keyboard shortcut.
    #[allow(dead_code)]
    pub fn caption(self) -> &'static str {
        match self {
            Self::Brush => "Brush (B)",
            Self::Eraser => "Eraser (E)",
            Self::Fill => "Fill Bucket (G)",
            Self::EyeDropper => "Eye Dropper (I)",
            Self::Select => "Select (S)",
        }
    }

    pub fn shortcut(self) -> char {
        match self {
            Self::Brush => 'b',
            Self::Eraser => 'e',
            Self::Fill => 'g',
            Self::EyeDropper => 'i',
            Self::Select => 's',
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Brush => "Brush: paint the active layer with the current palette entry (B)",
            Self::Eraser => "Eraser: clear cells on the active layer with the brush shape (E)",
            Self::Fill => "Fill: flood-fill contiguous equal cells on the active layer (G)",
            Self::EyeDropper => {
                "Eye Dropper: pick the tile's palette entry or entity properties (I)"
            }
            Self::Select => "Select: drag a rectangle of tiles for copy, cut and paste (S)",
        }
    }

    /// A crisp 16×16 monochrome toolbar icon drawn from code.
    pub fn icon(self) -> bevel::Image {
        let w = 16i32;
        let h = 16i32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let ink = [0x20u8, 0x20, 0x20, 0xff];
        let light = [0x60u8, 0x60, 0x60, 0xff];
        let put = |rgba: &mut Vec<u8>, x: i32, y: i32, color: [u8; 4]| {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                let at = ((y as u32 * w as u32 + x as u32) * 4) as usize;
                rgba[at..at + 4].copy_from_slice(&color);
            }
        };
        let rect = |rgba: &mut Vec<u8>, x: i32, y: i32, rw: i32, rh: i32, c: [u8; 4]| {
            for py in y..y + rh {
                for px in x..x + rw {
                    put(rgba, px, py, c);
                }
            }
        };
        match self {
            Self::Brush => {
                // A diagonal paintbrush: handle, ferrule and bristles.
                for i in 0..7 {
                    put(&mut rgba, 11 - i, 2 + i, ink);
                    put(&mut rgba, 12 - i, 2 + i, light);
                }
                for i in 0..4 {
                    rect(&mut rgba, 4 - i, 8 + i, 4, 2, ink);
                }
                rect(&mut rgba, 2, 12, 4, 2, light);
                put(&mut rgba, 1, 14, ink);
                put(&mut rgba, 2, 14, ink);
            }
            Self::Eraser => {
                // A tilted eraser block with a dark edge and light face.
                for i in 0..7 {
                    rect(&mut rgba, 2 + i, 7 - i / 2, 6, 5, ink);
                }
                for i in 0..5 {
                    rect(&mut rgba, 4 + i, 6 - i / 2, 4, 3, light);
                }
                rect(&mut rgba, 2, 12, 9, 2, ink);
            }
            Self::Fill => {
                // A paint bucket with a tilted handle and a drop.
                rect(&mut rgba, 4, 6, 7, 7, ink);
                rect(&mut rgba, 5, 4, 5, 3, ink);
                rect(&mut rgba, 5, 7, 5, 5, light);
                rect(&mut rgba, 12, 9, 2, 4, ink);
                put(&mut rgba, 12, 13, ink);
                put(&mut rgba, 13, 13, ink);
            }
            Self::EyeDropper => {
                // A pipette: bulb at top-right and a stepped tube to bottom-left.
                rect(&mut rgba, 10, 2, 4, 5, ink);
                rect(&mut rgba, 9, 4, 2, 4, ink);
                for i in 0..7 {
                    rect(&mut rgba, 3 + i, 12 - i, 3, 3, ink);
                }
                rect(&mut rgba, 2, 13, 2, 2, light);
            }
            Self::Select => {
                // A classic arrow pointer.
                const ARROW: [&str; 13] = [
                    "##..............",
                    "###.............",
                    "####............",
                    "#####...........",
                    "######..........",
                    "#######.........",
                    "########........",
                    "#########.......",
                    "##########......",
                    "#####...........",
                    "##.##...........",
                    "#..##...........",
                    "....##..........",
                ];
                for (y, row) in ARROW.iter().enumerate() {
                    for (x, ch) in row.chars().enumerate() {
                        if ch == '#' {
                            put(&mut rgba, x as i32 + 1, y as i32 + 1, ink);
                        }
                    }
                }
            }
        }
        bevel::Image::from_rgba(w as u32, h as u32, rgba)
            .unwrap_or_else(|_| bevel::Image::from_rgba(1, 1, vec![0; 4]).unwrap())
    }

    /// Resolves a plain key character to a tool shortcut.
    pub fn from_shortcut(ch: char) -> Option<Self> {
        let lower = ch.to_ascii_lowercase();
        Self::ALL.into_iter().find(|tool| tool.shortcut() == lower)
    }
}

/// The shared configurable 5×5 brush grid. Cells are indexed `[dy + 2][dx + 2]`;
/// the default is a 1×1 centre cell (D33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrushShape {
    pub cells: [[bool; 5]; 5],
}

impl Default for BrushShape {
    fn default() -> Self {
        let mut cells = [[false; 5]; 5];
        cells[2][2] = true;
        Self { cells }
    }
}

impl BrushShape {
    /// The shape's cell offsets relative to the cursor tile, ordered by dy then dx.
    pub fn offsets(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for (y, row) in self.cells.iter().enumerate() {
            for (x, on) in row.iter().enumerate() {
                if *on {
                    out.push((x as i32 - 2, y as i32 - 2));
                }
            }
        }
        out
    }

    /// Whether `(dx, dy)` (in `-2..=2`) is enabled.
    pub fn get(&self, dx: i32, dy: i32) -> bool {
        if !(-2..=2).contains(&dx) || !(-2..=2).contains(&dy) {
            return false;
        }
        self.cells[(dy + 2) as usize][(dx + 2) as usize]
    }

    /// Toggles one cell and returns its new state.
    pub fn toggle(&mut self, dx: i32, dy: i32) -> bool {
        if !(-2..=2).contains(&dx) || !(-2..=2).contains(&dy) {
            return false;
        }
        let cell = &mut self.cells[(dy + 2) as usize][(dx + 2) as usize];
        *cell = !*cell;
        *cell
    }

    #[allow(dead_code)]
    pub fn set(&mut self, dx: i32, dy: i32, on: bool) {
        if !(-2..=2).contains(&dx) || !(-2..=2).contains(&dy) {
            return;
        }
        self.cells[(dy + 2) as usize][(dx + 2) as usize] = on;
    }

    /// A square preset of `size`×`size` centred on the cursor (2×2 grows right/down).
    pub fn preset(size: i32) -> Self {
        let mut cells = [[false; 5]; 5];
        let start = -((size - 1) / 2);
        for dy in start..start + size {
            for dx in start..start + size {
                if (-2..=2).contains(&dx) && (-2..=2).contains(&dy) {
                    cells[(dy + 2) as usize][(dx + 2) as usize] = true;
                }
            }
        }
        Self { cells }
    }

    /// A short caption for the toolbar button: `1×1`, `2×2`, `3×3`, `5×5`, or `Custom`.
    pub fn summary(&self) -> String {
        for (name, size) in [("1×1", 1), ("2×2", 2), ("3×3", 3), ("5×5", 5)] {
            if *self == Self::preset(size) {
                return name.to_owned();
            }
        }
        "Custom".to_owned()
    }
}
