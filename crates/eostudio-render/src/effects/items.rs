//! Ground items (`gfx023`, `docs/rendering/effects.md` §1).

use eostudio_core::client_tables::{ClientTables, PlaceId};
use eostudio_core::gfx_ids;

use crate::types::{BitmapRef, BitmapSource, Blend, Sprite};

use super::clamp_i32;

/// One ground item on a tile, in insertion order (`docs/rendering/effects.md`
/// §1.4: the oldest item is drawn first and later items overlay it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundItem {
    /// Raw EIF `graphic_id` (`ItemValue::graphic`, `Itemvalues.cpp:157`).
    pub item_graphic: i64,
    /// Stack amount; only used when `is_gold` is true.
    pub amount: i64,
    /// True when this is item id 1 (`ItemId_Gold = 1`, `Itemvalue.h:4-8`).
    pub is_gold: bool,
}

/// The `gfx023` map resource id for a ground item, or `None` when the client
/// does not draw it.
///
/// `TMainForm.cpp:1660-1661` skips a record whose raw graphic is `0` (the
/// zero-based id would be negative) *before* the gold override, so a gold
/// record with raw graphic `0` draws nothing either. Gold then overrides the
/// zero-based id from `amount` (`TMainForm.cpp:1663-1674`); other items use
/// `2 * g + 99` (`Gfx_mapitems.cpp:83`).
pub fn ground_item_resource_with_tables(
    tables: &ClientTables,
    item_graphic: i64,
    amount: i64,
    is_gold: bool,
) -> Option<u32> {
    if item_graphic <= 0 {
        return None;
    }
    if is_gold {
        Some(tables.gold_ground_graphic(amount))
    } else {
        gfx_ids::item_ground_graphic(item_graphic)
    }
}

/// Ground item resource using the default 0.3.x tables.
pub fn ground_item_resource(item_graphic: i64, amount: i64, is_gold: bool) -> Option<u32> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    ground_item_resource_with_tables(&tables, item_graphic, amount, is_gold)
}

/// Sprites for one ground item centred on the tile diamond whose view-space
/// origin is `tile_anchor` (`docs/rendering/effects.md` §1.3).
///
/// With `w`/`h` the loaded bitmap dimensions (`GetGraphicSize`,
/// `Gfx_mapitems.cpp:337-350`):
///
/// ```text
/// dst = tile_anchor + (32 - w/2, 16 - h/2)
/// ```
///
/// (`TMainForm.cpp:1679-1684`). The source bitmap is drawn whole with black
/// colour-key transparency (`BlitClipped`, `TMainForm.cpp:1685-1688`;
/// `Gfx_game.cpp:410-429`), so `src_rect` is `None` and `blend` is
/// [`Blend::Keyed`]. Returns an empty vector when the item is skipped or its
/// bitmap is missing from `source`.
pub fn ground_item_sprites(
    source: &dyn BitmapSource,
    item_graphic: i64,
    amount: i64,
    is_gold: bool,
    tile_anchor: (i32, i32),
) -> Vec<Sprite> {
    let tables = source.client_tables();
    let Some(resource) = ground_item_resource_with_tables(&tables, item_graphic, amount, is_gold)
    else {
        return Vec::new();
    };
    let src = BitmapRef::new(23, resource);
    let Some((width, height)) = source.size(src) else {
        return Vec::new();
    };
    let half_w = i64::from(width / 2);
    let half_h = i64::from(height / 2);
    let anchor = tables.place(PlaceId::ItemAnchor);
    let dst = (
        clamp_i32(i64::from(tile_anchor.0) + i64::from(anchor.x) - half_w),
        clamp_i32(i64::from(tile_anchor.1) + i64::from(anchor.y) - half_h),
    );
    vec![Sprite {
        src,
        src_rect: None,
        dst,
        flip_x: false,
        blend: Blend::Keyed,
    }]
}

/// Sprites for several ground items on one tile, preserving list order.
///
/// `items` must be in the client's insertion order: `MapItems::SortByPosition`
/// swaps only strictly out-of-order `(y, x)` pairs
/// (`Sys_items.cpp:148-173`), so equal-tile items stay in insertion order and
/// are drawn oldest first (`TMainForm.cpp:1650-1698`;
/// `docs/rendering/effects.md` §1.4).
pub fn ground_item_sprites_for_tile(
    source: &dyn BitmapSource,
    items: &[GroundItem],
    tile_anchor: (i32, i32),
) -> Vec<Sprite> {
    let mut sprites = Vec::new();
    for item in items {
        sprites.extend(ground_item_sprites(
            source,
            item.item_graphic,
            item.amount,
            item.is_gold,
            tile_anchor,
        ));
    }
    sprites
}
