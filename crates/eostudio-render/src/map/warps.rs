//! Stable warp-marker colours for the map editor (r7-map point 1).
//!
//! Warps that lead to the same destination map share one colour; different
//! destination maps get different colours. Local warps (leading to a tile of
//! the map they stand on) are grouped by landing tile, with adjacent tiles
//! merged into one group. Groups are numbered in destination order so colours
//! never depend on file order. After twelve colours the marker pattern changes
//! (solid, outline, ringed, striped). A warp without a valid destination is
//! drawn grey with a question mark.

use std::collections::{BTreeMap, BTreeSet, HashMap};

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

/// One warp input for [`WarpGroups`], independent of field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarpEntry<'a> {
    /// Source tile on the map the warp stands on.
    pub source_tile: Option<(i32, i32)>,
    /// Destination map key, when the warp has one.
    pub dest_map: Option<&'a str>,
    /// Landing tile on the destination map.
    pub dest_tile: (i32, i32),
    /// Whether the destination map exists in the project.
    pub valid_destination: bool,
}

/// One linked group of warps on a map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarpGroup {
    /// Group id (index in [`WarpGroups::groups`]).
    pub id: usize,
    /// Whether this group stays on the current map.
    pub local: bool,
    /// Destination map key (the current map for local groups).
    pub dest_map: Option<String>,
    /// Warp indices (record order) in this group.
    pub warps: Vec<usize>,
    /// Unique source tiles of the warps in this group, sorted.
    pub source_tiles: Vec<(i32, i32)>,
    /// Unique landing tiles of the warps in this group, sorted.
    pub landing_tiles: Vec<(i32, i32)>,
}

/// Resolved group of one warp input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarpRecordGroup {
    pub source_tile: Option<(i32, i32)>,
    pub dest_map: Option<String>,
    pub dest_tile: (i32, i32),
    pub valid: bool,
    pub local: bool,
    pub group: Option<usize>,
}

/// Grouped warps of one map. Computed once per map revision and cached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WarpGroups {
    records: Vec<WarpRecordGroup>,
    groups: Vec<WarpGroup>,
    source_groups: HashMap<(i32, i32), Vec<usize>>,
    landing_groups: HashMap<(i32, i32), Vec<usize>>,
    source_counts: HashMap<(i32, i32), usize>,
}

fn group_find(parent: &mut [usize], mut index: usize) -> usize {
    let mut root = index;
    while parent[root] != root {
        root = parent[root];
    }
    while parent[index] != root {
        let next = parent[index];
        parent[index] = root;
        index = next;
    }
    root
}

fn group_union(parent: &mut [usize], a: usize, b: usize) {
    let ra = group_find(parent, a);
    let rb = group_find(parent, b);
    if ra != rb {
        let (keep, drop) = if ra <= rb { (ra, rb) } else { (rb, ra) };
        parent[drop] = keep;
    }
}

impl WarpGroups {
    /// Groups every warp on `current_map`.
    ///
    /// Two valid warps belong to one group when:
    /// - both are local and have the same landing tile, or
    /// - they lead to the same map, their source tiles touch (including
    ///   diagonally) and their landing tiles are the same or touch.
    ///
    /// The relation is transitive. Hashing by tile keeps this O(n) even on the
    /// 883-warp Castle maze map.
    pub fn compute(current_map: &str, entries: &[WarpEntry<'_>]) -> Self {
        let mut records: Vec<WarpRecordGroup> = entries
            .iter()
            .map(|entry| WarpRecordGroup {
                source_tile: entry.source_tile,
                dest_map: entry.dest_map.map(str::to_owned),
                dest_tile: entry.dest_tile,
                valid: entry.valid_destination && entry.dest_map.is_some(),
                local: entry.valid_destination && entry.dest_map == Some(current_map),
                group: None,
            })
            .collect();
        let mut source_counts: HashMap<(i32, i32), usize> = HashMap::new();
        for entry in entries {
            if let Some(tile) = entry.source_tile {
                *source_counts.entry(tile).or_insert(0) += 1;
            }
        }

        let mut parent: Vec<usize> = (0..entries.len()).collect();
        let mut map_ids: HashMap<String, usize> = HashMap::new();
        let mut next_map_id = 0usize;
        let mut active: Vec<(usize, usize, (i32, i32), (i32, i32), bool)> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            if !records[index].valid {
                continue;
            }
            let Some(source) = entry.source_tile else {
                continue;
            };
            let Some(dest_map) = entry.dest_map else {
                continue;
            };
            let map_id = match map_ids.get(dest_map) {
                Some(&id) => id,
                None => {
                    let id = next_map_id;
                    next_map_id += 1;
                    map_ids.insert(dest_map.to_owned(), id);
                    id
                }
            };
            active.push((index, map_id, source, entry.dest_tile, records[index].local));
        }

        // (a) Local warps with the same landing tile.
        let mut local_first: HashMap<(i32, i32), usize> = HashMap::new();
        for &(index, _, _, dest_tile, local) in &active {
            if !local {
                continue;
            }
            if let Some(&first) = local_first.get(&dest_tile) {
                group_union(&mut parent, first, index);
            } else {
                local_first.insert(dest_tile, index);
            }
        }

        // (b) Same destination map, touching source tiles and same/touching
        // landing tiles. Hash by (destination map, source tile) and check the
        // nine neighbouring source tiles instead of all warp pairs.
        let mut by_source: HashMap<(usize, (i32, i32)), Vec<usize>> = HashMap::new();
        for &(index, map_id, source, _, _) in &active {
            by_source.entry((map_id, source)).or_default().push(index);
        }
        let dest_of = |index: usize| entries[index].dest_tile;
        for &(index, map_id, source, dest_tile, _) in &active {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let neighbour = (source.0 + dx, source.1 + dy);
                    let Some(candidates) = by_source.get(&(map_id, neighbour)) else {
                        continue;
                    };
                    for &other in candidates {
                        if other <= index {
                            continue;
                        }
                        let other_dest = dest_of(other);
                        if (dest_tile.0 - other_dest.0).abs() <= 1
                            && (dest_tile.1 - other_dest.1).abs() <= 1
                        {
                            group_union(&mut parent, index, other);
                        }
                    }
                }
            }
        }

        let mut root_members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(index, _, _, _, _) in &active {
            let root = group_find(&mut parent, index);
            root_members.entry(root).or_default().push(index);
        }
        let mut drafts: Vec<(String, bool, Vec<usize>)> = root_members
            .into_values()
            .map(|members| {
                let first = members[0];
                let dest_map = records[first].dest_map.clone().unwrap_or_default();
                let local = records[first].local;
                (dest_map, local, members)
            })
            .collect();
        drafts.sort_by(|left, right| {
            let key = |draft: &(String, bool, Vec<usize>)| {
                let mut sources: Vec<(i32, i32)> = draft
                    .2
                    .iter()
                    .filter_map(|&index| records[index].source_tile)
                    .collect();
                sources.sort_unstable();
                let mut landings: Vec<(i32, i32)> = draft
                    .2
                    .iter()
                    .map(|&index| records[index].dest_tile)
                    .collect();
                landings.sort_unstable();
                (
                    draft.0.clone(),
                    draft.1,
                    landings.first().copied().unwrap_or((0, 0)),
                    sources.first().copied().unwrap_or((0, 0)),
                )
            };
            key(left).cmp(&key(right))
        });

        let mut groups = Vec::with_capacity(drafts.len());
        for (id, (dest_map, local, mut members)) in drafts.into_iter().enumerate() {
            members.sort_unstable();
            let mut source_tiles: Vec<(i32, i32)> = members
                .iter()
                .filter_map(|&index| records[index].source_tile)
                .collect();
            source_tiles.sort_unstable();
            source_tiles.dedup();
            let mut landing_tiles: Vec<(i32, i32)> = members
                .iter()
                .map(|&index| records[index].dest_tile)
                .collect();
            landing_tiles.sort_unstable();
            landing_tiles.dedup();
            for &index in &members {
                records[index].group = Some(id);
            }
            groups.push(WarpGroup {
                id,
                local,
                dest_map: Some(dest_map),
                warps: members,
                source_tiles,
                landing_tiles,
            });
        }

        let mut source_groups: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        let mut landing_groups: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for group in &groups {
            for &tile in &group.source_tiles {
                let list = source_groups.entry(tile).or_default();
                if !list.contains(&group.id) {
                    list.push(group.id);
                }
            }
            if group.local {
                for &tile in &group.landing_tiles {
                    let list = landing_groups.entry(tile).or_default();
                    if !list.contains(&group.id) {
                        list.push(group.id);
                    }
                }
            }
        }
        Self {
            records,
            groups,
            source_groups,
            landing_groups,
            source_counts,
        }
    }

    /// Resolved info for every input warp, in input order.
    pub fn records(&self) -> &[WarpRecordGroup] {
        &self.records
    }

    /// All groups, in deterministic id order.
    pub fn groups(&self) -> &[WarpGroup] {
        &self.groups
    }

    /// Group of warp input `index`, if it has a valid destination and source tile.
    pub fn group_of(&self, index: usize) -> Option<usize> {
        self.records.get(index).and_then(|record| record.group)
    }

    /// Group by id.
    pub fn group(&self, id: usize) -> Option<&WarpGroup> {
        self.groups.get(id)
    }

    /// Group ids containing a warp on source tile `tile`.
    pub fn groups_at_source(&self, tile: (i32, i32)) -> Vec<usize> {
        self.source_groups.get(&tile).cloned().unwrap_or_default()
    }

    /// Local group ids whose landing tiles include `tile`.
    pub fn groups_at_landing(&self, tile: (i32, i32)) -> Vec<usize> {
        self.landing_groups.get(&tile).cloned().unwrap_or_default()
    }

    /// Number of warp records (including invalid ones) standing on `tile`.
    pub fn warp_count_at_source(&self, tile: (i32, i32)) -> usize {
        self.source_counts.get(&tile).copied().unwrap_or(0)
    }

    /// Every local landing tile on the map, sorted.
    pub fn local_landing_tiles(&self) -> Vec<(i32, i32)> {
        let mut tiles: Vec<(i32, i32)> = self.landing_groups.keys().copied().collect();
        tiles.sort_unstable();
        tiles
    }
}
