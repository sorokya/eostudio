//! Calm warp display and grouping by destination (r7-warps).
//!
//! Two warps of a map belong to one group when they are local and share a
//! landing tile, or when they lead to the same map, their source tiles touch
//! (including diagonally) and their landing tiles are the same or touch. The
//! relation is transitive. A warp to another map groups by the touching-tile
//! rule only, so two separate doors to the same place stay two groups.
//!
//! At rest only two colours exist: pale diamonds for local warps and blue
//! diamonds for warps to another map, on top of thin pale landing outlines.
//! A warp without a valid destination stays a gray question mark.

use std::collections::{BTreeMap, HashMap};

use crate::types::BitmapRef;

use super::EDITOR_MARKER_GFX;

/// Pale colour of a local warp marker.
pub const WARP_LOCAL_COLOR: [u8; 3] = [238, 236, 226];
/// Blue of a warp that leaves the map (`[72,180,255]`).
pub const WARP_OTHER_COLOR: [u8; 3] = [72, 180, 255];
/// Grey used for a warp marker whose destination is missing or unknown.
pub const WARP_INVALID_COLOR: [u8; 3] = [0x86, 0x86, 0x90];
/// Amber used when pointing at a local warp group.
pub const WARP_HIGHLIGHT_LOCAL_COLOR: [u8; 3] = [255, 176, 32];
/// Blue used when pointing at a group of warps to another map.
pub const WARP_HIGHLIGHT_OTHER_COLOR: [u8; 3] = [72, 180, 255];
/// Alpha of a group floor fill (about half opaque).
pub const WARP_HIGHLIGHT_FILL_ALPHA: u8 = 128;
/// Alpha of the pointed tile and landing highlight.
pub const WARP_HIGHLIGHT_POINTED_ALPHA: u8 = 196;
/// Alpha of non-group markers and landing outlines (about a fifth).
pub const WARP_HIGHLIGHT_FADED_ALPHA: u8 = 51;
/// Alpha of the weaker landing-tile fill and outline in a highlighted group.
pub const WARP_HIGHLIGHT_WEAK_ALPHA: u8 = 72;

/// Which part of a highlighted warp the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarpPointKind {
    Warp,
    Landing,
}

/// The groups to highlight and where the pointer is, for the map scene.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WarpHighlight {
    /// Highlighted group ids.
    pub groups: Vec<usize>,
    /// Pointer tile when pointing at a warp or local landing tile.
    pub pointed_tile: Option<(i32, i32)>,
    /// Whether the pointed tile is a warp source or a local landing tile.
    pub pointed_kind: Option<WarpPointKind>,
}

/// Synthetic resource id of the small pale local warp diamond (16x8).
pub const WARP_LOCAL_MARKER: u32 = 100;
/// Synthetic resource id of the blue other-map warp diamond (22x10).
pub const WARP_OTHER_MARKER: u32 = 101;
/// Synthetic resource id of the grey question-mark marker (32x16).
pub const WARP_INVALID_MARKER: u32 = 102;
/// Synthetic resource id of the thin pale local landing-tile outline (64x32).
pub const WARP_LANDING_OUTLINE_MARKER: u32 = 103;
/// Synthetic resource id of the amber local group fill (64x32).
pub const WARP_FILL_LOCAL_MARKER: u32 = 104;
/// Synthetic resource id of the blue other-map group fill (64x32).
pub const WARP_FILL_OTHER_MARKER: u32 = 105;
/// Synthetic resource id of the bright landing outline used while pointing.
pub const WARP_HIGHLIGHT_OUTLINE_MARKER: u32 = 106;

/// The two resting warp marker kinds plus the invalid destination marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarpMarkerKind {
    Local,
    Other,
    Invalid,
}

impl WarpMarkerKind {
    /// The synthetic bitmap of this marker kind.
    pub const fn marker_ref(self) -> BitmapRef {
        let id = match self {
            Self::Local => WARP_LOCAL_MARKER,
            Self::Other => WARP_OTHER_MARKER,
            Self::Invalid => WARP_INVALID_MARKER,
        };
        BitmapRef::new(EDITOR_MARKER_GFX, id)
    }

    /// Natural bitmap size of this marker kind.
    pub const fn size(self) -> (i32, i32) {
        match self {
            Self::Local => (16, 8),
            Self::Other => (22, 10),
            Self::Invalid => (32, 16),
        }
    }

    /// Marker RGB.
    pub const fn color(self) -> [u8; 3] {
        match self {
            Self::Local => WARP_LOCAL_COLOR,
            Self::Other => WARP_OTHER_COLOR,
            Self::Invalid => WARP_INVALID_COLOR,
        }
    }
}

/// Synthetic bitmap reference for a resting warp marker of `kind`.
pub fn warp_marker_ref(kind: WarpMarkerKind) -> BitmapRef {
    kind.marker_ref()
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
        struct ActiveWarp {
            index: usize,
            map_id: usize,
            source: (i32, i32),
            dest: (i32, i32),
            local: bool,
        }
        let mut active: Vec<ActiveWarp> = Vec::new();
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
            active.push(ActiveWarp {
                index,
                map_id,
                source,
                dest: entry.dest_tile,
                local: records[index].local,
            });
        }

        // (a) Local warps with the same landing tile.
        let mut local_first: HashMap<(i32, i32), usize> = HashMap::new();
        for warp in &active {
            if !warp.local {
                continue;
            }
            if let Some(&first) = local_first.get(&warp.dest) {
                group_union(&mut parent, first, warp.index);
            } else {
                local_first.insert(warp.dest, warp.index);
            }
        }

        // (b) Same destination map, touching source tiles and same/touching
        // landing tiles. Hash by (destination map, source tile) and check the
        // nine neighbouring source tiles instead of all warp pairs.
        let mut by_source: HashMap<(usize, (i32, i32)), Vec<usize>> = HashMap::new();
        for warp in &active {
            by_source
                .entry((warp.map_id, warp.source))
                .or_default()
                .push(warp.index);
        }
        let dest_of = |index: usize| entries[index].dest_tile;
        for warp in &active {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let neighbour = (warp.source.0 + dx, warp.source.1 + dy);
                    let Some(candidates) = by_source.get(&(warp.map_id, neighbour)) else {
                        continue;
                    };
                    for &other in candidates {
                        if other <= warp.index {
                            continue;
                        }
                        let other_dest = dest_of(other);
                        if (warp.dest.0 - other_dest.0).abs() <= 1
                            && (warp.dest.1 - other_dest.1).abs() <= 1
                        {
                            group_union(&mut parent, warp.index, other);
                        }
                    }
                }
            }
        }

        let mut root_members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for warp in &active {
            let root = group_find(&mut parent, warp.index);
            root_members.entry(root).or_default().push(warp.index);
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
