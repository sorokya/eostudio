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
            Self::Brush => "Paint the active layer with the current palette/stamp (B)",
            Self::Eraser => "Erase the active layer with the brush shape (E)",
            Self::Fill => "Flood-fill contiguous equal cells on the active layer (G)",
            Self::EyeDropper => "Load the tile's palette/stamp into the palette (I)",
            Self::Select => "Select a rectangle of tiles for copy, cut and paste (S)",
        }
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
}
