//! Stable warp-marker colours for the map editor (r7-map point 1).
//!
//! Warps that lead to the same destination map share one colour; different
//! destination maps get different colours. Local warps (leading to a tile of
//! the map they stand on) are grouped by landing tile, with adjacent tiles
//! merged into one group. Groups are numbered in destination order so colours
//! never depend on file order. After twelve colours the marker pattern changes
//! (solid, outline, ringed, striped). A warp without a valid destination is
//! drawn grey with a question mark.

use std::collections::{BTreeMap, BTreeSet};

use crate::types::BitmapRef;

use super::EDITOR_MARKER_GFX;

/// Number of distinct warp colours before the marker pattern repeats.
pub const WARP_COLOR_COUNT: usize = 12;
/// Number of marker patterns used for repeated colours.
pub const WARP_PATTERN_COUNT: u8 = 4;
/// First synthetic resource id of a coloured warp marker inside
/// [`EDITOR_MARKER_GFX`].
pub const WARP_MARKER_BASE: u32 = 100;
/// Synthetic resource id of the grey "no valid destination" warp marker.
pub const WARP_INVALID_MARKER: u32 =
    WARP_MARKER_BASE + WARP_COLOR_COUNT as u32 * WARP_PATTERN_COUNT as u32;

/// Twelve clearly different marker colours: distinct in brightness as well as
/// hue and separated under red-green colour-blindness simulation.
pub const WARP_PALETTE: [[u8; 3]; WARP_COLOR_COUNT] = [
    [0, 114, 255],
    [255, 214, 0],
    [220, 30, 30],
    [0, 200, 220],
    [255, 130, 0],
    [150, 60, 220],
    [120, 220, 60],
    [255, 120, 190],
    [255, 255, 255],
    [20, 60, 150],
    // The owner's deep brown [140, 70, 20] was brightened to [180, 90, 20]
    // so it stays distinct from red [220, 30, 30] under deuteranopia.
    [180, 90, 20],
    [0, 130, 90],
];

/// Grey used for a warp marker whose destination is missing or unknown.
pub const WARP_INVALID_COLOR: [u8; 3] = [0x86, 0x86, 0x90];

/// Colour, pattern and validity of one warp marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WarpStyle {
    pub color: u8,
    pub pattern: u8,
    pub valid: bool,
}

impl Default for WarpStyle {
    fn default() -> Self {
        Self {
            color: 0,
            pattern: 0,
            valid: true,
        }
    }
}

impl WarpStyle {
    /// The grey question-mark style for a warp without a valid destination.
    pub const fn invalid() -> Self {
        Self {
            color: 0,
            pattern: 0,
            valid: false,
        }
    }

    /// The RGB colour of this marker.
    pub fn color_rgb(self) -> [u8; 3] {
        if self.valid {
            warp_color_rgb(self.color)
        } else {
            WARP_INVALID_COLOR
        }
    }

    /// The synthetic bitmap reference for this marker.
    pub fn marker_ref(self) -> BitmapRef {
        if self.valid {
            warp_marker_ref(self.color, self.pattern)
        } else {
            BitmapRef::new(EDITOR_MARKER_GFX, WARP_INVALID_MARKER)
        }
    }
}

/// RGB of palette entry `color` (wrapped into the palette).
pub fn warp_color_rgb(color: u8) -> [u8; 3] {
    WARP_PALETTE[usize::from(color) % WARP_COLOR_COUNT]
}

/// Synthetic bitmap reference for a warp marker with `color` and `pattern`.
pub fn warp_marker_ref(color: u8, pattern: u8) -> BitmapRef {
    let color = color % WARP_COLOR_COUNT as u8;
    let pattern = pattern % WARP_PATTERN_COUNT;
    let id = WARP_MARKER_BASE + u32::from(pattern) * WARP_COLOR_COUNT as u32 + u32::from(color);
    BitmapRef::new(EDITOR_MARKER_GFX, id)
}

/// Parses a synthetic warp marker resource id into `(color, pattern)`.
pub fn warp_marker_parts(id: u32) -> Option<(u8, u8)> {
    let offset = id.checked_sub(WARP_MARKER_BASE)?;
    let limit = WARP_COLOR_COUNT as u32 * WARP_PATTERN_COUNT as u32;
    if offset >= limit {
        return None;
    }
    let pattern = (offset / WARP_COLOR_COUNT as u32) as u8;
    let color = (offset % WARP_COLOR_COUNT as u32) as u8;
    Some((color, pattern))
}

/// Destination of one warp record, for [`assign_warp_styles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarpDest<'a> {
    /// Destination map key, when the warp has one.
    pub dest_map: Option<&'a str>,
    /// Landing tile on the destination map.
    pub dest_tile: (i32, i32),
    /// Whether the destination map exists in the project.
    pub valid_destination: bool,
}

impl<'a> WarpDest<'a> {
    /// Invalid warp without a destination map.
    pub const fn invalid() -> Self {
        Self {
            dest_map: None,
            dest_tile: (0, 0),
            valid_destination: false,
        }
    }

    fn is_valid(self) -> bool {
        self.valid_destination && self.dest_map.is_some()
    }
}

/// Assigns stable styles to `warps` standing on `current_map`.
///
/// Valid warps to another map are grouped by destination map key. Valid warps
/// leading back to `current_map` are grouped by landing tile, merging adjacent
/// tiles (Chebyshev distance at most 1) into one group. Groups are sorted by
/// destination map and then landing tile so the same project always gets the
/// same colours regardless of file order.
pub fn assign_warp_styles(current_map: &str, warps: &[WarpDest<'_>]) -> Vec<WarpStyle> {
    // Local landing tiles: union adjacent tiles (including diagonal neighbours).
    let mut local_tiles: BTreeSet<(i32, i32)> = BTreeSet::new();
    for warp in warps {
        if warp.is_valid() && warp.dest_map == Some(current_map) {
            local_tiles.insert(warp.dest_tile);
        }
    }
    let mut parent: BTreeMap<(i32, i32), (i32, i32)> =
        local_tiles.iter().map(|tile| (*tile, *tile)).collect();
    fn find(parent: &mut BTreeMap<(i32, i32), (i32, i32)>, tile: (i32, i32)) -> (i32, i32) {
        let root = *parent.get(&tile).unwrap_or(&tile);
        if root == tile {
            return tile;
        }
        let resolved = find(parent, root);
        parent.insert(tile, resolved);
        resolved
    }
    let tiles: Vec<(i32, i32)> = local_tiles.iter().copied().collect();
    for (index, &a) in tiles.iter().enumerate() {
        for &b in &tiles[index + 1..] {
            if (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1 {
                let ra = find(&mut parent, a);
                let rb = find(&mut parent, b);
                if ra != rb {
                    let (keep, drop) = if ra <= rb { (ra, rb) } else { (rb, ra) };
                    parent.insert(drop, keep);
                }
            }
        }
    }
    let mut cluster_min: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::new();
    for &tile in &tiles {
        let root = find(&mut parent, tile);
        cluster_min
            .entry(root)
            .and_modify(|min| *min = (*min).min(tile))
            .or_insert(tile);
    }

    // Build sorted group keys.
    type GroupKey = (String, Option<(i32, i32)>);
    let mut groups: BTreeSet<GroupKey> = BTreeSet::new();
    for warp in warps {
        if !warp.is_valid() {
            continue;
        }
        let Some(dest_map) = warp.dest_map else {
            continue;
        };
        if dest_map == current_map {
            let root = find(&mut parent, warp.dest_tile);
            let min = cluster_min.get(&root).copied().unwrap_or(warp.dest_tile);
            groups.insert((dest_map.to_owned(), Some(min)));
        } else {
            groups.insert((dest_map.to_owned(), None));
        }
    }
    let ranks: BTreeMap<GroupKey, usize> = groups
        .into_iter()
        .enumerate()
        .map(|(rank, key)| (key, rank))
        .collect();

    warps
        .iter()
        .map(|warp| {
            if !warp.is_valid() {
                return WarpStyle::invalid();
            }
            let Some(dest_map) = warp.dest_map else {
                return WarpStyle::invalid();
            };
            let key = if dest_map == current_map {
                let root = find(&mut parent, warp.dest_tile);
                let min = cluster_min.get(&root).copied().unwrap_or(warp.dest_tile);
                (dest_map.to_owned(), Some(min))
            } else {
                (dest_map.to_owned(), None)
            };
            let rank = ranks.get(&key).copied().unwrap_or(0);
            WarpStyle {
                color: (rank % WARP_COLOR_COUNT) as u8,
                pattern: ((rank / WARP_COLOR_COUNT) % usize::from(WARP_PATTERN_COUNT)) as u8,
                valid: true,
            }
        })
        .collect()
}
