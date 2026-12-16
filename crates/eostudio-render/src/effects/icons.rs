//! Inventory, paperdoll and spell icons (`gfx023`/`gfx025`,
//! `docs/rendering/effects.md` §2).

use eostudio_core::gfx_ids;

use crate::types::{BitmapRef, IRect};

/// A bitmap reference plus an optional source crop, ready for a [`crate::Sprite`].
pub type IconBitmap = (BitmapRef, Option<IRect>);

fn source_rect_to_irect(rect: gfx_ids::SourceRect) -> IRect {
    IRect::new(
        rect.x as i32,
        rect.y as i32,
        rect.width as i32,
        rect.height as i32,
    )
}

/// Inventory icon in `gfx023` for a raw EIF `graphic_id`.
///
/// Resource `2*g + 100` (`Gfx_mapitems.cpp:123,220`;
/// `Gfx_interface.cpp:2474-2475`). The client blits the whole bitmap with no
/// centering, scaling or crop (`Gfx_interface.cpp:2471-2483`;
/// `docs/rendering/effects.md` §2.2), so `src_rect` is `None`. Raw graphic `0`
/// yields `None`, matching [`gfx_ids::item_inventory_icon`].
pub fn inventory_icon(item_graphic: i64) -> Option<IconBitmap> {
    let id = gfx_ids::item_inventory_icon(item_graphic)?;
    Some((BitmapRef::new(23, id), None))
}

/// Number of inventory grid cells `(columns, rows)` occupied by an EIF
/// `size` value (`docs/rendering/effects.md` §2.1).
pub fn inventory_cells(size: u8) -> (u8, u8) {
    gfx_ids::item_grid_span(size)
}

/// Paperdoll/equipment slot icon in `gfx023`.
///
/// The paperdoll uses the same inventory-icon resource (`Gfx_game.cpp:2078-2090`,
/// `Gfx_mapitems.cpp:123`; `docs/rendering/effects.md` §2.3), but only draws a
/// slot when its stored `graphic = raw - 1` is `> 0` (`Gfx_game.cpp:2118-2177`),
/// so raw graphic values `0` and `1` return `None`.
pub fn paperdoll_icon(item_graphic: i64) -> Option<IconBitmap> {
    if item_graphic <= 1 {
        return None;
    }
    inventory_icon(item_graphic)
}

/// The normal or highlighted spell/skill icon frame in `gfx025`.
///
/// Resource `icon + 100` (`Gfx_mapicons.cpp:41,60`) and source rect
/// `(34 * frame, 0, 34, 32)` from [`gfx_ids::spell_icon_frame_rect`]
/// (`Gfx_icon.cpp:32-43`; `docs/rendering/effects.md` §2.4); `highlighted`
/// selects frame 1, otherwise frame 0.
pub fn spell_icon(icon_graphic: i64, highlighted: bool) -> Option<IconBitmap> {
    spell_icon_at_frame(icon_graphic, if highlighted { 1 } else { 0 })
}

/// Spell/skill icon frame `0` (normal) or `1` (highlighted); out-of-range
/// frames fall back to frame 0 (`Gfx_icon.cpp:32-43`).
pub fn spell_icon_at_frame(icon_graphic: i64, frame: i32) -> Option<IconBitmap> {
    let id = gfx_ids::spell_icon(icon_graphic)?;
    let rect = source_rect_to_irect(gfx_ids::spell_icon_frame_rect(frame));
    Some((BitmapRef::new(25, id), Some(rect)))
}

/// Record-thumbnail bitmap for a `graphic:<file>` role, matching
/// [`gfx_ids::icon_resource`] but returning the library number and crop for
/// the renderer/app thumbnail code.
///
/// Items use their inventory icon, NPCs their standing frame, spell icons
/// their normal frame and spell effects their base layer resource (whole
/// sheet; the app crops spell icons separately with
/// [`record_icon_source_rect`]).
pub fn record_icon_bitmap(gfx_file: &str, graphic: i64) -> Option<IconBitmap> {
    match gfx_file {
        gfx_ids::GFX_ITEMS => inventory_icon(graphic),
        gfx_ids::GFX_NPCS => {
            let id = gfx_ids::npc_standing_frame(graphic)?;
            Some((BitmapRef::new(21, id), None))
        }
        gfx_ids::GFX_ICONS => spell_icon(graphic, false),
        gfx_ids::GFX_EFFECTS => {
            let id = gfx_ids::spell_effect_first_frame(graphic)?;
            Some((BitmapRef::new(24, id), None))
        }
        _ => None,
    }
}

/// The source crop a record thumbnail takes before scaling for `gfx_file`.
///
/// Spell icons crop to their normal 34x32 frame
/// (`docs/rendering/effects.md` §2.4); all other graphics libraries are
/// single bitmaps.
pub fn record_icon_source_rect(gfx_file: &str) -> Option<IRect> {
    match gfx_file {
        gfx_ids::GFX_ICONS => Some(source_rect_to_irect(gfx_ids::spell_icon_frame_rect(0))),
        _ => None,
    }
}
