//! Graphic resource-id formulas for schema `graphic:<file>` roles (M3 A2).
//!
//! EO Studio stores a record's graphic field as the value read from the pub
//! file, and the client derives one or more resource ids in an EGF from that
//! value. The formulas differ per graphics library; every one below is derived
//! from the 0.3.29K client source in `eo-verity/client/game-0.3.29k/`, with the
//! relevant lines cited on each function.
//!
//! A graphic value of `0` means "no graphic" and always yields `None` (no
//! resource ids). Arithmetic is checked, so out-of-range values also yield
//! `None` instead of wrapping.
//!
//! The schema presets declare exactly four `graphic:<file>` roles:
//! `items` -> `gfx023`, `npcs` -> `gfx021`, and `spells` -> `gfx025` (icon) and
//! `gfx024` (effect). The `0.0.28` and `0.3.x` presets agree on all four.

/// The items graphics library (`GfxLibrary_MapItems = 23`;
/// `Fileprotection.h:48`).
pub const GFX_ITEMS: &str = "gfx023";
/// The NPC sprites graphics library (`GfxLibrary_Npcs = 21`;
/// `Fileprotection.h:46`).
pub const GFX_NPCS: &str = "gfx021";
/// The spell-effect graphics library (`GfxLibrary_Effects = 24`;
/// `Fileprotection.h:49`).
pub const GFX_EFFECTS: &str = "gfx024";
/// The spell-icon graphics library (`GfxLibrary_MapIcons = 25`;
/// `Fileprotection.h:50`).
pub const GFX_ICONS: &str = "gfx025";

fn checked_resource(value: i64, scale: i64, offset: i64) -> Option<u32> {
    if value <= 0 {
        return None;
    }
    let resource = value.checked_mul(scale)?.checked_add(offset)?;
    u32::try_from(resource).ok()
}

/// The hard-coded item id of gold (`ItemId_Gold = 1`, `Itemvalue.h:4-8`).
pub const GOLD_ITEM_ID: i64 = 1;

/// Zero-based `item_graphic` id of a gold pile for `amount`.
///
/// Ground gold overrides the item's own zero-based graphic id from the stack
/// amount with a sequence of independent `if`s (`TMainForm.cpp:1663-1674`;
/// `docs/rendering/effects.md` §1.2):
///
/// | Amount | `item_graphic` id |
/// |---|---:|
/// | `<= 1` | 134 |
/// | `> 1` | 135 |
/// | `> 99` | 136 |
/// | `> 9999` | 137 |
/// | `> 99999` | 138 |
pub const fn gold_pile_graphic(amount: i64) -> u32 {
    if amount > 99999 {
        138
    } else if amount > 9999 {
        137
    } else if amount > 99 {
        136
    } else if amount > 1 {
        135
    } else {
        134
    }
}

/// Map resource id in `gfx023` of a gold pile for `amount`.
///
/// `ItemGraphics` loads `2 * item_graphic + 101` (`Gfx_mapitems.cpp:83`), so
/// the gold ids `134..=138` map to resources `369, 371, 373, 375, 377`
/// (`TMainForm.cpp:1665-1677`; `docs/rendering/effects.md` §1.2). The
/// surrounding `item_graphic >= 0` guard (`TMainForm.cpp:1660-1661`) is the
/// caller's record-graphic check; this helper only applies the amount table.
pub const fn gold_ground_graphic(amount: i64) -> u32 {
    2 * gold_pile_graphic(amount) + 101
}

/// Inventory cell span `(columns, rows)` for an EIF item `size` value.
///
/// The client's `ItemSize` enum is `0=1x1, 1=1x2, 2=1x3, 3=1x4, 4=2x1,
/// 5=2x2, 6=2x3, 7=2x4` (`items.toml:69-77`). `Ctrl_inventory.cpp:760-770`
/// (also `Gfx_interface.cpp:2442-2452`) computes:
///
/// ```text
/// extra_cols = size > 3 ? 1 : 0
/// extra_rows = size > 3 ? size - 4 : size
/// span = (extra_cols + 1, extra_rows + 1)
/// ```
///
/// The cell count only decides placement and hover bounds; it does not scale
/// the icon (`docs/rendering/effects.md` §2.1-2.2).
pub const fn item_grid_span(size: u8) -> (u8, u8) {
    let extra_cols = if size > 3 { 1 } else { 0 };
    let extra_rows = if size > 3 { size - 4 } else { size };
    (extra_cols + 1, extra_rows + 1)
}

/// Resource id of an item's ground (map) graphic in `gfx023`.
///
/// The client's `ItemValues::GetGraphic` returns the raw EIF `graphic` value
/// (`Itemvalues.cpp:352-357`); map-item drawing subtracts one
/// (`TMainForm.cpp:1660`: `item_graphic = GetGraphic(item_id) - 1`) and
/// `ItemGraphics` loads `2 * graphic_id + 101` (`Gfx_mapitems.cpp:83`), where
/// `graphic_id` is that zero-based wrapper id. Therefore, for the raw record
/// value `g`: `2 * (g - 1) + 101 = 2 * g + 99`.
pub fn item_ground_graphic(graphic: i64) -> Option<u32> {
    checked_resource(graphic, 2, 99)
}

/// Resource id of an item's inventory icon in `gfx023`.
///
/// Inventory/sub-item drawing also subtracts one from the raw EIF graphic
/// (`Ctrl_inventory.cpp:2074`; `Gfx_interface.cpp:2474`) and
/// `ItemGraphics` loads `2 * graphic_id + 102` for sub-items
/// (`Gfx_mapitems.cpp:123,220`). For the raw record value `g`:
/// `2 * (g - 1) + 102 = 2 * g + 100`.
pub fn item_inventory_icon(graphic: i64) -> Option<u32> {
    checked_resource(graphic, 2, 100)
}

/// Resource id of an NPC's first standing frame in `gfx021`.
///
/// `Gfx_mapnpcs.cpp:243` computes `resource_id = 40 * graphic_id + 61` from
/// the raw ENF `graphic` value (`Npcs::AddNpc` accepts 1-based graphics,
/// `Sys_npcs.cpp:839-842`). The first front frame (frame 0) is loaded from
/// that exact resource id (`Gfx_mapnpcs.cpp:78,253`), and standing NPCs facing
/// down or right draw the front sheet's frame 0 (`Gfx_global_npcs.cpp:167-180`;
/// right is mirrored from the same frame). There is no subtract-one here.
///
/// A blank thumbnail for an NPC is faithful, not a formula error: in the
/// 0.0.28 test data, `ancient_wraith` uses graphic 171, whose resources
/// 6901-6904 exist in `gfx021` as 45x67 all-black (RGB 0,0,0) bitmaps. The
/// client's pure-black colour key makes them transparent too (see the colour
/// key citation in `thumbs.rs`), so that unused graphic draws nothing.
pub fn npc_standing_frame(graphic: i64) -> Option<u32> {
    checked_resource(graphic, 40, 61)
}

/// A rectangular crop in resource pixels (origin top-left) taken before a
/// record thumbnail is scaled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The source rectangle of the frame a `graphic:<file>` role uses for its
/// record thumbnail, or `None` when the whole bitmap is the icon.
///
/// Spell icons (`gfx025`) are two 34x32 frames side by side: frame 0 (normal)
/// at x = 0 and frame 1 (highlighted) at x = 34. `IconResource::GetIconRect`
/// returns `{ left = 34 * frame, top = 0, right = 34 * frame + 34,
/// bottom = 32 }` (`eo-verity/client/game-0.3.29k/Gfx_icon.cpp:32-43`), and the
/// interface draws the normal icon with `GetIconRect(0)`
/// (`Gfx_interface.cpp:2281,2320,2374,2413`). The thumbnail therefore crops to
/// the first frame before scaling. Other libraries are single bitmaps.
pub fn source_rect(gfx_file: &str) -> Option<SourceRect> {
    match gfx_file {
        GFX_ICONS => Some(spell_icon_frame_rect(0)),
        _ => None,
    }
}

/// Source rectangle of a `gfx025` spell/skill icon frame.
///
/// `IconResource::GetIconRect(frame)` clamps any frame outside `0..=1` to `0`
/// and returns `{ left = 34 * frame, top = 0, right = 34 * frame + 34,
/// bottom = 32 }` (`Gfx_icon.cpp:32-43`; `docs/rendering/effects.md` §2.4).
/// Frame 0 is the normal icon, frame 1 the highlighted icon; there is no third
/// frame.
pub const fn spell_icon_frame_rect(frame: i32) -> SourceRect {
    let frame = if frame < 0 || frame > 1 { 0 } else { frame };
    let left = 34 * frame as u32;
    SourceRect {
        x: left,
        y: 0,
        width: 34,
        height: 32,
    }
}

/// Source rectangle of one frame of a `gfx024` spell-effect layer sheet.
///
/// `EffectResource::GetFrameRect(frame)` (`Gfx_effect.cpp:39-62`;
/// `docs/rendering/effects.md` §3.2, §6.1):
///
/// ```text
/// if sheet_width > 80:
///     frame_w = sheet_width / frame_count   // integer division
///     rect = (frame_w * frame, 0, frame_w, sheet_height)
/// else:
///     rect = (0, 0, sheet_width, sheet_height) // whole narrow sheet
/// ```
///
/// There is no clamp of `frame` to `0..frame_count`; special overrides use
/// frames 3/4. A zero `frame_count` cannot divide and returns `None`. Callers
/// apply the same sheet dimensions of the last enabled layer to all layers
/// (`Gfx_effect.cpp:93-96`).
pub fn effect_frame_rect(
    sheet_width: u32,
    sheet_height: u32,
    frame_count: u32,
    frame: u32,
) -> Option<SourceRect> {
    if frame_count == 0 {
        return None;
    }
    if sheet_width > 80 {
        let frame_width = sheet_width / frame_count;
        let left = frame_width.checked_mul(frame)?;
        Some(SourceRect {
            x: left,
            y: 0,
            width: frame_width,
            height: sheet_height,
        })
    } else {
        Some(SourceRect {
            x: 0,
            y: 0,
            width: sheet_width,
            height: sheet_height,
        })
    }
}

/// Resource id of a spell's icon in `gfx025`.
///
/// `SkillValues` reads the raw ESF `icon` field (`Skillvalues.cpp:164`), and
/// the interface requests it directly with `GetGraphic(skill->icon)`
/// (`Gfx_interface.cpp:2309,2391`; `Gfx_game.cpp:2291,2296`). `IconGraphics`
/// loads resource `graphic_id + 100` (`Gfx_mapicons.cpp:60`), so the formula is
/// `icon + 100`. (The resource is a two-frame 34x32 sheet; `Gfx_icon.cpp:33-43`
/// picks the frames.)
pub fn spell_icon(graphic: i64) -> Option<u32> {
    checked_resource(graphic, 1, 100)
}

/// Base resource id (layer 0) of a spell effect's first frame in `gfx024`.
///
/// `SkillValues` reads the raw ESF `graphic` field (`Skillvalues.cpp:165`);
/// spell casts pass `graphic - 1` as the effect id (`Packetproces.cpp:1722`,
/// `1749`, `1774`). `EffectGraphics` loads the three layers starting at
/// `3 * graphic_id + 101` (`Gfx_mapeffects.cpp:60`), where `graphic_id` is that
/// zero-based effect id (`Gfx_effect.cpp:72` confirms
/// `effect_index = (base_resource_id - 101) / 3`). For the raw record value
/// `g`: `3 * (g - 1) + 101 = 3 * g + 98`. The first frame of the layer is at
/// the sheet's left edge (`Gfx_effect.cpp:39-59`).
pub fn spell_effect_first_frame(graphic: i64) -> Option<u32> {
    checked_resource(graphic, 3, 98)
}

/// The three consecutive layer resources of a spell effect in `gfx024`:
/// base, blended and solid (`Gfx_effect.cpp:71-107`).
///
/// Not every effect enables all three layers; the magic mapper's
/// `base_layer`/`blend_layer`/`solid_layer` flags decide which are loaded
/// (`Gfx_effect.cpp:79-81`). A caller that needs the first present layer can
/// probe these ids in order.
pub fn spell_effect_layers(graphic: i64) -> Option<[u32; 3]> {
    let base = spell_effect_first_frame(graphic)?;
    Some([base, base.checked_add(1)?, base.checked_add(2)?])
}

/// All resource ids a `graphic:<file>` role value resolves to in its library.
///
/// - `gfx023` (items): inventory icon, then ground graphic.
/// - `gfx021` (NPCs): the standing down/right frame.
/// - `gfx025` (spell icons): the icon resource.
/// - `gfx024` (spell effects): the three layer resources (base, blend, solid).
///
/// Graphic value `0` (or a negative/overflowing value) returns an empty vector.
/// An unknown `graphic:<file>` has no known EO formula and also returns empty;
/// callers should show the table's generic icon instead of guessing.
pub fn resource_ids(gfx_file: &str, graphic: i64) -> Vec<u32> {
    match gfx_file {
        GFX_ITEMS => [item_inventory_icon(graphic), item_ground_graphic(graphic)]
            .into_iter()
            .flatten()
            .collect(),
        GFX_NPCS => npc_standing_frame(graphic).into_iter().collect(),
        GFX_ICONS => spell_icon(graphic).into_iter().collect(),
        GFX_EFFECTS => spell_effect_layers(graphic)
            .map(|layers| layers.to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The single resource id to use as a record's thumbnail for a
/// `graphic:<file>` role value, or `None` when there is no graphic or no
/// formula for the library.
///
/// Items use their inventory icon, NPCs their standing frame, spell icons
/// their icon, and spell effects their base layer.
pub fn icon_resource(gfx_file: &str, graphic: i64) -> Option<u32> {
    match gfx_file {
        GFX_ITEMS => item_inventory_icon(graphic),
        GFX_NPCS => npc_standing_frame(graphic),
        GFX_ICONS => spell_icon(graphic),
        GFX_EFFECTS => spell_effect_first_frame(graphic),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_formulas_match_the_client_pair() {
        assert_eq!(item_inventory_icon(0), None);
        assert_eq!(item_ground_graphic(0), None);
        assert_eq!(item_inventory_icon(-1), None);

        // Dagger (raw EIF graphic 38) owns resources 175 (map) and 176
        // (inventory); Gold (35) owns 169 and 170 in the 0.0.28 test data.
        assert_eq!(item_ground_graphic(35), Some(169));
        assert_eq!(item_inventory_icon(35), Some(170));
        assert_eq!(item_ground_graphic(38), Some(175));
        assert_eq!(item_inventory_icon(38), Some(176));
        assert_eq!(item_inventory_icon(474), Some(1048));
    }

    #[test]
    fn npc_standing_frame_formula() {
        assert_eq!(npc_standing_frame(0), None);
        assert_eq!(npc_standing_frame(-1), None);
        assert_eq!(npc_standing_frame(1), Some(101));
        assert_eq!(npc_standing_frame(34), Some(1421));
        assert_eq!(npc_standing_frame(240), Some(9661));
    }

    #[test]
    fn spell_icon_uses_the_first_frame_of_its_sheet() {
        // Gfx_icon.cpp:32-43: two 34x32 frames side by side; frame 0 is the
        // normal (non-hover) icon.
        assert_eq!(
            source_rect(GFX_ICONS),
            Some(SourceRect {
                x: 0,
                y: 0,
                width: 34,
                height: 32,
            })
        );
        assert_eq!(source_rect(GFX_ITEMS), None);
        assert_eq!(source_rect(GFX_NPCS), None);
        assert_eq!(source_rect(GFX_EFFECTS), None);
        assert_eq!(source_rect("gfx999"), None);
    }

    #[test]
    fn spell_icon_and_effect_formulas() {
        assert_eq!(spell_icon(0), None);
        assert_eq!(spell_icon(1), Some(101));
        assert_eq!(spell_icon(14), Some(114));

        assert_eq!(spell_effect_first_frame(0), None);
        assert_eq!(spell_effect_first_frame(1), Some(101));
        assert_eq!(spell_effect_first_frame(10), Some(128));
        assert_eq!(spell_effect_first_frame(34), Some(200));
        assert_eq!(spell_effect_layers(1), Some([101, 102, 103]));
        assert_eq!(spell_effect_layers(10), Some([128, 129, 130]));
    }

    #[test]
    fn overflow_is_none() {
        assert_eq!(item_inventory_icon(i64::MAX), None);
        assert_eq!(npc_standing_frame(i64::MAX), None);
    }

    #[test]
    fn resource_ids_dispatch_by_library() {
        assert_eq!(resource_ids(GFX_ITEMS, 35), vec![170, 169]);
        assert_eq!(resource_ids(GFX_NPCS, 1), vec![101]);
        assert_eq!(resource_ids(GFX_ICONS, 1), vec![101]);
        assert_eq!(resource_ids(GFX_EFFECTS, 1), vec![101, 102, 103]);
        assert!(resource_ids(GFX_ITEMS, 0).is_empty());
        assert!(resource_ids("gfx999", 10).is_empty());
    }

    #[test]
    fn icon_resource_prefers_the_record_thumbnail() {
        assert_eq!(icon_resource(GFX_ITEMS, 35), Some(170));
        assert_eq!(icon_resource(GFX_NPCS, 34), Some(1421));
        assert_eq!(icon_resource(GFX_ICONS, 1), Some(101));
        assert_eq!(icon_resource(GFX_EFFECTS, 1), Some(101));
        assert_eq!(icon_resource(GFX_ITEMS, 0), None);
        assert_eq!(icon_resource("gfx001", 5), None);
    }
}
