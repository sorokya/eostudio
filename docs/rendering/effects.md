# Items and spell/map effects — rendering specification (Endless Online 0.3.29K)

This document is the rendering reference for items, inventory/paperdoll/spell icons,
ground items, spell effects (`gfx024`), and the other map-level effects a preview must
reproduce. It is derived from the rebuilt 0.3.29K client and compares the 0.0.28 client
where behaviour differs.

## Citation and evidence conventions

- A bare `File.cpp:line` citation is relative to
  [`eo-verity/client/game-0.3.29k/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k).
- A citation prefixed `0.0.28/` is relative to
  [`eo-verity/client/game/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game).
- EO Studio files are cited by repository-relative path (`gfx_ids.rs`, `items.toml`,
  `spells.toml`).
- **[verified]** means the statement follows directly from the cited source lines.
  **[inferred]** means it is an interpretation, a wall-clock extrapolation from timer
  constants, or a consequence of two cited pieces of code that the client does not state
  explicitly. Anything not marked **[inferred]** is verified in code.
- Integer divisions in this document are C++ integer divisions (truncation toward zero)
  unless stated otherwise. Rectangles are `[left, top, right, bottom)` with right/bottom
  exclusive, matching the client's DirectDraw blits.

## Source-of-truth files

Primary client files: `Fileprotection.h`, `Gfxprotection.h`, `Gfxprotection.cpp`,
`Itemvalues.cpp`/`Itemvalue.h`, `Skillvalues.cpp`, `Sys_items.cpp`/`Sys_item.h`,
`Gfx_mapitems.cpp`/`Gfx_mapitem.h`, `Gfx_item.cpp`, `Gfx_subitem.cpp`,
`Gfx_useritem.h`, `Gfx_mapicons.cpp`/`Gfx_mapicon.h`, `Gfx_icon.cpp`,
`Gfx_mapeffects.cpp`/`Gfx_mapeffect.h`, `Gfx_effect.cpp`/`Gfx_effect.h`,
`Sys_magicmap.cpp`/`Sys_magicmap.h`, `Sys_effect.cpp`/`Sys_effects.cpp`,
`Sys_players.cpp`/`Sys_player.cpp`/`Sys_player.h`, `Sys_npcs.cpp`/`Sys_npc.cpp`,
`Gfx_game.cpp`, `Gfx_interface.cpp`, `Gfx_alpha.cpp`, `Gfx_global_sprites.cpp`,
`Gfx_global_npcs.cpp`, `Gfx_player.cpp`, `Gfx_emotebuffer.cpp`, `Ctrl_inventory.cpp`,
`Ctrl_paperdoll.cpp`, `Ctrl_spells.cpp`, `Ctrl_notification.cpp`, `Ctrl_notification.h`,
`Ctrl_game.h`, `Packetproces.cpp`, `Mapprotection.cpp`, `TMainForm.cpp`.

---

## 0. EO Studio field names, IDs, and consistency with `gfx_ids.rs`

### 0.1 Field mapping

| EO Studio preset field | Client structure/field | Read/use in client |
|---|---|---|
| `items.toml` `graphic_id` | `ItemValue::graphic` (`unsigned short`) | Raw EIF field read as `DecodeNumber(2)` (`Itemvalues.cpp:157`; getter `Itemvalues.cpp:352-358`; struct `Itemvalue.h:48`). |
| `items.toml` `size` | `ItemValue::size` (`unsigned char`) | Raw EIF byte (`Itemvalues.cpp:196`; getter `Itemvalues.cpp:360-366`; struct `Itemvalue.h:84`). The client treats it as the 0-based `ItemSize` value: `Size1x1=0 … Size2x4=7` (`items.toml:69-77`). |
| `items.toml` `type`, `subtype`, `special`, `name` | `ItemValue::type`, `subtype`, `special`, `name` | Loaded at `Itemvalues.cpp:153-160`; struct at `Itemvalue.h:47-51`. Item record id is 1-based: records are constructed with `new ItemValue(Count() + 1)` (`Itemvalues.cpp:154`) and accessed as `GetItem(item_id - 1)` (`Sys_items.cpp:34`). |
| `spells.toml` `icon_id` | `SkillValue::icon` | Raw ESF 2-byte number, `DecodeNumber(2)` (`Skillvalues.cpp:164`). EO Studio names the pub field `icon_id`; the client calls it `icon` (`spells.toml:65-73`). |
| `spells.toml` `graphic_id` | `SkillValue::graphic` | Raw ESF 2-byte number, `DecodeNumber(2)` (`Skillvalues.cpp:165`). EO Studio names it `graphic_id`; the client calls it `graphic` (`spells.toml:77-85`). |
| `spells.toml` `chant` | `SkillValue::shout` | ESF shout/chant string (`Skillvalues.cpp:161-163`; preset field `chant` at `spells.toml:55-61`). |
| `spells.toml` `type` | `SkillValue::type` | Read at `Skillvalues.cpp:171`; client values used: `0=Heal`, `1=Attack`, `2=Bard`, `3=Discover` (`Ctrl_spells.cpp:830-846`, `Packetproces.cpp:1700,1738,1765`; preset enum `spells.toml:25-29`). Spell id is 1-based: `new SkillValue(Count() + 1)` (`Skillvalues.cpp:158`), accessed as `GetSkill(spell_id - 1)` (`Gfx_interface.cpp:2297`). |

The hard-coded gold item id is 1: `ItemId_Gold = 1` (`Itemvalue.h:4-8`).

### 0.2 Graphics libraries

`Fileprotection.h:21-53` defines the libraries used here:

- `GfxLibrary_GameInterface = 2` (`Fileprotection.h:25`; `INTERFACE_GFX_FILE 2`, `Gfxprotection.h:141`).
- `GfxLibrary_CharacterBodies = 8` (`Fileprotection.h:31`).
- `GfxLibrary_Npcs = 21` (`Fileprotection.h:46`).
- `GfxLibrary_MapItems = 23` (`Fileprotection.h:48`).
- `GfxLibrary_Effects = 24` (`Fileprotection.h:49`).
- `GfxLibrary_MapIcons = 25` (`Fileprotection.h:50`): the client enum's legacy
  name for the spell/skill icon library; EO Studio calls `gfx025` **Spell Icons**.

### 0.2.1 Interface artwork (`gfx001`/`gfx002`)

`gfx001` (Menu Interface) and `gfx002` (Game Interface) mostly use black as
paint rather than as the `(0, 0, 0)` transparency key. EO Studio therefore
draws standalone bitmaps from those two libraries unkeyed on an opaque black
background (graphics grid thumbnails, detail preview, picker and tooltips).
Composite scenes the client itself draws keyed (the map tile cursor and the
inventory panel background) keep their keyed blend.

### 0.3 Consistency check with `crates/eostudio-core/src/gfx_ids.rs`

All four derived formulas in `gfx_ids.rs` agree with the 0.3.29K code:

| `gfx_ids.rs` function | Formula | Client derivation | Agreement |
|---|---|---|---|
| `item_ground_graphic` (`gfx_ids.rs:46-48`) | `2*g + 99` | raw `g`, zero-based `g-1`, map resource `2*(g-1)+101 = 2*g+99` (`TMainForm.cpp:1660`, `Gfx_mapitems.cpp:83`) | **[verified]** |
| `item_inventory_icon` (`gfx_ids.rs:57-59`) | `2*g + 100` | raw `g`, zero-based `g-1`, window icon resource `2*(g-1)+102 = 2*g+100` (`Gfx_interface.cpp:2474`, `Gfx_mapitems.cpp:123`, `Gfx_mapitems.cpp:220`) | **[verified]** |
| `spell_icon` (`gfx_ids.rs:119-121`) | `g + 100` | raw ESF `icon`, resource `icon + 100` (`Skillvalues.cpp:164`, `Gfx_interface.cpp:2298`, `Gfx_mapicons.cpp:60`) | **[verified]** |
| `spell_effect_first_frame` / `spell_effect_layers` (`gfx_ids.rs:133-147`) | `3*g + 98`, layers `base..+2` | cast passes `graphic - 1`, load base `3*(graphic-1)+101 = 3*g+98`, layers `+0/+1/+2` (`Packetproces.cpp:1722`, `Gfx_mapeffects.cpp:60`, `Gfx_effect.cpp:72`) | **[verified]** |
| `source_rect(GFX_ICONS)` (`gfx_ids.rs:99-109`) | `(0,0,34,32)` | `GetIconRect(0)` is `left=34*0, top=0, right=34, bottom=32` (`Gfx_icon.cpp:33-43`) | **[verified]** |

Nuances and omissions in `gfx_ids.rs` that a renderer must add:

1. `spell_effect_layers` returns all three candidate ids `[base, base+1, base+2]` for every
   `graphic > 0` (`gfx_ids.rs:144-147`), but the client only loads the layers whose
   `MagicMapper` flags are true (`Gfx_effect.cpp:79-105`); disabled layers are neither
   requested nor loaded. See §3.2.
2. `gfx_ids.rs` does not encode the gold-pile override (`item_graphic` forced to
   `134..138` for item id 1, `TMainForm.cpp:1663-1674`), nor per-effect frame/loop counts
   and flags (`Sys_magicmap.cpp:8-228`).
3. `gfx_ids.rs` treats `graphic <= 0` as no graphic (`gfx_ids.rs:30-36`). The client's
   player and map-effect paths reject `effect_id < 0` (`Sys_players.cpp:2570-2571`,
   `Sys_effects.cpp:71-72`), but `Npcs::StartEffect` has no bounds check
   (`Sys_npcs.cpp:772-791`), so a spell cast on an NPC with raw `graphic = 0` passes
   `effect_id = -1` into the mapper arrays in the original code (**[inferred]**:
   out-of-bounds access / undefined behaviour; `gfx_ids.rs` deliberately does not
   reproduce that). See open questions.
4. `gfx_ids.rs` does not restrict the effect index to the initialized mapper range
   `0..=33` (`Sys_magicmap.cpp:8-112`; only indices `0..=33` are assigned in the
   constructor).

---

## 1. Ground items

### 1.1 Resource id and size (verified)

Let `g = ItemValues::GetGraphic(item_id)` be the raw EIF `graphic` field
(`Itemvalues.cpp:352-358`; field loaded from `DecodeNumber(2)` at `Itemvalues.cpp:157`).
The client computes the zero-based item graphic id:

```
zero_based_id = g - 1
```

and skips the item when `zero_based_id < 0` (`TMainForm.cpp:1660-1661`). For a non-gold
item, the loaded map-item resource id in `gfx023` (`GfxLibrary_MapItems = 23`,
`Fileprotection.h:48`) is:

```
map_resource_id = 2 * zero_based_id + 101 = 2*g + 99
```

(`Gfx_mapitems.cpp:82-84`; `TMainForm.cpp:1677` requests using `item_graphic`). The
inventory/window icon resource is `2*zero_based_id + 102 = 2*g + 100`
(`Gfx_mapitems.cpp:123`, `Gfx_mapitems.cpp:220`). The naming `2 * graphic_id + 101`
where `graphic_id` is already `raw - 1` matches `gfx_ids.rs:40-48` and its test
(`gfx_ids.rs:200-206`).

The bitmap is loaded at its original pixel dimensions (`LoadSurface` copies the resource
size, `Tmainform.h:274-298`, `Gfx_mapitems.cpp:83-85`), and `GetGraphicSize` returns the
stored `width`/`height` (`Gfx_mapitems.cpp:337-350`). No scaling or cropping is performed.

### 1.2 Gold piles: thresholds and resource ids (verified)

Gold is item id `1` (`Itemvalue.h:4-8`). For ground items the client first checks
`item_graphic >= 0` from the raw graphic field, then, if `item_id == ItemId_Gold`,
overrides the zero-based id solely from `amount` (`TMainForm.cpp:1660-1674`):

| Amount condition | `item_graphic` (zero-based id) | Loaded map resource `2*id + 101` (`Gfx_mapitems.cpp:83`) |
|---|---:|---:|
| `amount <= 1` | `134` | `369` |
| `amount > 1` | `135` | `371` |
| `amount > 99` | `136` | `373` |
| `amount > 9999` | `137` | `375` |
| `amount > 99999` | `138` | `377` |

The checks are a sequence of independent `if`s, so the final value is the largest
threshold passed (`TMainForm.cpp:1665-1673`). Because the gold override is inside the
`item_graphic >= 0` guard, a gold record whose raw `graphic` is `0` is not drawn at all
(`TMainForm.cpp:1660-1661`). The same threshold table is repeated for chests
(`Gfx_game.cpp:827-839`), the crafter window (`Gfx_game.cpp:1629-1641`), and both trade
sides (`Gfx_game.cpp:1934-1945`, `Gfx_game.cpp:1974-1985`). Locker and shop windows use
`GetGraphic(item_id) - 1` without the gold override (`Gfx_game.cpp:1019-1031`,
`Gfx_game.cpp:1731-1742`), and inventory/paperdoll icons never use the gold-pile
override (§2).

### 1.3 Anchor/offset on the tile (verified)

For tile `(x, y)`, the client's map-view tile origin is:

```
tile_screen_x = scroll_x + (32*x - 32*y) + 278
tile_screen_y = scroll_y + (16*x + 16*y) + 134
```

(`TMainForm.cpp:1619-1622`; `scroll_x/y` are `map->GetScrollOffsetX/Y()`). With
`w = item_size.width`, `h = item_size.height` from `GetGraphicSize(item_graphic)`:

```
item_x = tile_screen_x + 32 - w/2
item_y = tile_screen_y + 16 - h/2
```

(`TMainForm.cpp:1679-1684`). The item is centered on the tile's `(tile_screen_x+32,
tile_screen_y+16)` anchor by integer division. All items are drawn as one
`BlitClipped(item_x, item_y, item_surface, full_surface_rect)` call with source color-key
transparency and no blending (`TMainForm.cpp:1685-1688`; `Gfx_game.cpp:410-429`).
Black (pixel value `0`) is the color key (`Gfx_item.cpp:15-18`; color-key setup in
`Tmainform.h:276-298`). `BlitClipped` coordinates are relative to the map view; the
actual offscreen destination adds `view_clip_rect.left = 9` and `.top = 8`, and is
clipped to the 620x300 `view_rect` (`Gfx_game.cpp:132-139`, `Gfx_game.cpp:410-429`).
Tiles are iterated by increasing map row `n` from `first_y - 1` to `last_y`, and within
each row by increasing column `ii` (`TMainForm.cpp:1613-1616`).

### 1.4 Draw order among items on one tile (verified)

`MapItems` keeps one vector `items` (`Sys_items.h:10-18`). `SortByPosition` bubble-sorts
it by increasing `y`, then increasing `x`; two items with equal `(x, y)` are never
swapped by the sort (`Sys_items.cpp:148-173`: swaps only when `y[i] > y[i+1]`, or
`y[i] == y[i+1] && x[i] > x[i+1]`). New items are appended to the end of the vector
(`Sys_items.cpp:176-183`, protected items too at `Sys_items.cpp:187-197`). The map
renderer walks the item vector with a single monotonically increasing `item_index` and,
when a tile matches, continues incrementing while the next item also matches the same
tile (`TMainForm.cpp:1650-1698`). Therefore, for multiple items on one tile:

- the oldest/earliest inserted item is drawn first; later-inserted items are drawn on top
  of it (opaque non-keyed pixels overwrite earlier pixels);
- draw order on equal tiles is insertion order, which is the order of the client's item
  list and is not re-sorted by uid or item id.

Within a tile, ground items are drawn after the tile cursor highlight and before overlay
tiles, objects, players, NPCs, map effects, masks, walls and tops (`TMainForm.cpp:1636-1708`,
`TMainForm.cpp:1709-1738`, `TMainForm.cpp:1991`, `TMainForm.cpp:2194-2238`).

Item name hover labels are drawn later over the map by `SpriteGlobalGraphics::DrawNameLabel`
(`Gfx_global_sprites.cpp:1409-1425`), with text selected in `MapItems::UpdateHoverLabel`
(`Sys_items.cpp:18-95`: gold shows amount first, stacks show `name xamount`).

---

## 2. Inventory icons, paperdoll/equipment icons, spell icons

### 2.1 Inventory grid geometry and item size (verified)

The inventory grid cell size is 26 pixels (`INVENTORY_CELL_SIZE 26`,
`Ctrl_inventory.h:11-13`, same value in `0.0.28/Ctrl_inventory.cpp:13`). In 0.3.29K the
grid has 17 columns (`col 0..16`) and 4 rows (`row 0..3`), with grid origin
`(x=114, y=339)` for item blits:

```
col = (x - 114) / 26
row = (y - 339) / 26
```

with bounds `row in [0,3]`, `col in [0,16]` and hit-area test `x > 109 && y > 333`
(`Ctrl_inventory.cpp:751-756`, `Ctrl_inventory.cpp:1044-1048`).

The item `size` field (`Itemvalues.cpp:196`, `Itemvalues.cpp:360-366`) is an `ItemSize`
enum: `0=1x1, 1=1x2, 2=1x3, 3=1x4, 4=2x1, 5=2x2, 6=2x3, 7=2x4`
(`items.toml:69-77`). The client derives cell span with the constant
`ITEM_SIZE_MAX_NARROW = 3` (`Ctrl_inventory.h:13`; `Gfx_interface.cpp:2514`):

```
extra_cols = (size > 3) ? 1 : 0
extra_rows = (size > 3) ? (size - 4) : size
span_cols  = extra_cols + 1
span_rows  = extra_rows + 1
```

(`Ctrl_inventory.cpp:760-770`, `Ctrl_inventory.cpp:1405-1416`,
`Ctrl_inventory.cpp:1800-1812`, `Gfx_interface.cpp:2442-2452`). Thus size `0..3` spans
1 x (size+1) cells, and size `4..7` spans 2 x (size-3) cells. Placement requires the
span to fit inside the grid: rows `try_row + extra_rows <= 3`, columns
`try_col + extra_cols <= 16` (`Ctrl_inventory.cpp:1813-1816`).

### 2.2 Inventory icon resource, position, centering, drag (verified)

The inventory grid uses the **inventory icon** resource in `gfx023`
(`GfxLibrary_MapItems`, `Fileprotection.h:48`), not the ground graphic:

```
graphic_index = ItemValues::GetGraphic(item_id) - 1
icon_resource = 2 * graphic_index + 102 = 2*g + 100
```

(`Gfx_interface.cpp:2474-2475`; loading at `Gfx_mapitems.cpp:101-133`,
`Gfx_mapitems.cpp:207-239`; color key at `Gfx_subitem.cpp:10-18` and
`Tmainform.h:276-298`). The icon is blitted at the top-left of the item's first cell,
with the **whole bitmap** and **no centering, scaling, or crop**:

```
dst_x = 26 * grid_x + 114
dst_y = 26 * grid_y + 339
BltFast(dst_x, dst_y, icon_surface, full_surface_rect, SRCCOLORKEY)
```

(`Gfx_interface.cpp:2471-2483`). The cell's size field only determines which cells the
item occupies and the hover/drop/tooltip bounds; it does not resize or reposition the
icon bitmap. Hover highlights draw one 23x23 slot highlight per occupied cell at
`(26*col + 26*hover_col + 115, 26*row + 26*hover_row + 339)` using
`GetSlotHighlightRect(highlight_state)` (23px wide, 23px tall, source top
`23*state + 163`, `state = 1` normal hover, `2` drop blocked)
(`Gfx_interface.cpp:2440-2469`, `Gfx_interface.cpp:673-681`). The hover bounds check
uses `hover_col + last_col <= 17` and `hover_row + last_row <= 3`
(`Gfx_interface.cpp:2456-2459`); note the column comparison is `<= 17` even though
valid grid columns end at 16 (verified literal; possible off-by-one in the source).

While dragging an item, the icon is drawn centered around the cursor using size-derived
half extents and half-blended:

```
if size > 3: half_width = 24; half_height = 12*size - 36
else:        half_width = 12; half_height = 12*size + 12
draw_x = drag_x - half_width
draw_y = drag_y - half_height
```

then source-rect clipping against screen edges `[0,640) x [0,480)` and
`HalfBlendBlt` (`Gfx_interface.cpp:2507-2573`). No centering offsets are applied in the
grid itself (`Gfx_interface.cpp:2481-2483`).

If an item has raw `graphic = 0`, `graphic_index = -1` is passed to
`RequestSubItemGraphic` without the `>= 0` guard used by the ground-item path
(`Gfx_interface.cpp:2474-2475` vs `TMainForm.cpp:1660-1661`); `SubItemWrapper::graphic_id`
is `unsigned short` (`Gfx_useritem.h:7-12`), so the original code would request a wrapped
large id rather than skip (**[inferred]** from the two cited facts; see open questions).

### 2.3 Paperdoll window / equipment icons (verified)

The paperdoll window stores each equipped item's `graphic` as `GetGraphic(item_id) - 1`
and stores its `size` from `GetSize(item_id)` (`Ctrl_paperdoll.cpp:951-1054`). Drawing
uses `DrawSubItem` (`Gfx_game.cpp:2078-2090`), which requests the same `gfx023`
inventory icon through `RequestSubItemGraphic` → resource `2*(g-1)+102 = 2*g+100`
(`Gfx_game.cpp:2080-2086`, `Gfx_mapitems.cpp:123`) and blits the full bitmap with
source color key and no scaling (`Gfx_game.cpp:2085-2086`). A slot is only drawn when its
stored `graphic` is `> 0` (`Gfx_game.cpp:2118-2177`), so raw `graphic = 1`
(zero-based id 0) is not drawn in the paperdoll (verified condition).

Weapon, armor, shield and head use `GetPaperdollSlotOffset(item_size)`
(`Gfx_game.cpp:314-331`):

```
slot_width = 23
slot_height = 23
if item_size < 4:
    slot_height = slot_height + 26 * item_size
else:
    slot_width = 49
    slot_height = slot_height + 26 * item_size - 104
offset.x = (55 - slot_width) / 2
offset.y = (101 - slot_height) / 2
```

All slot destinations are relative to the paperdoll window origin `(window_x, window_y)`
(`Gfx_game.cpp:2094-2178`):

| Slot | Destination before `DrawSubItem` | Uses `GetPaperdollSlotOffset`? |
|---|---|---|
| weapon | `(window_x + offset.x + 21, window_y + offset.y + 80)` | full `(x,y)` (`Gfx_game.cpp:2118-2124`) |
| armor | `(window_x + offset.x + 86, window_y + offset.y + 80)` | full `(x,y)` (`Gfx_game.cpp:2125-2131`) |
| shield | `(window_x + offset.x + 151, window_y + offset.y + 80)` | full `(x,y)` (`Gfx_game.cpp:2132-2138`) |
| head | `(window_x + 91, window_y + offset.y - 2)` | `y` only; `x` fixed (`Gfx_game.cpp:2139-2144`) |
| necklace | `(window_x + 156, window_y + 50)` | no (`Gfx_game.cpp:2145-2147`) |
| gloves | `(window_x + 26, window_y + 187)` | no (`Gfx_game.cpp:2148-2150`) |
| boots | `(window_x + 91, window_y + 218)` | no (`Gfx_game.cpp:2151-2153`) |
| belt | `(window_x + 91, window_y + 187)` | no (`Gfx_game.cpp:2154-2156`) |
| ring 1 / ring 2 | `(window_x + 151, window_y + 187)` / `(window_x + 184, window_y + 187)` | no (`Gfx_game.cpp:2157-2162`) |
| armlet 1 / 2 | `(window_x + 151, window_y + 218)` / `(window_x + 184, window_y + 218)` | no (`Gfx_game.cpp:2163-2168`) |
| bracer 1 / 2 | `(window_x + 151, window_y + 249)` / `(window_x + 184, window_y + 249)` | no (`Gfx_game.cpp:2169-2174`) |
| accessory | `(window_x + 54, window_y + 249)` | no (`Gfx_game.cpp:2175-2177`) |

`DrawSubItem` itself performs no centering; the `slot_offset` is the only centering term,
and only for slots in the table above that call it. The paperdoll window frame is blitted
from `paperdoll_surface` with `GetPaperdollFrameRect(frame_index)` (frames 405x290
stacked at `top = 290*frame`, `Gfx_game.cpp:2860-2868`), loaded from
`InterfaceBitmap_PaperdollBackground = 149` (`Gfxprotection.h:59`,
`Gfxprotection.cpp:658`).

**On-character equipment sheets are a different pipeline (not item icons).** A character
wears equipment drawn into the 68x84 player frame sheets from the gender-specific
libraries `GfxLibrary_FemaleHair/MaleHair/Boots/Armor/Hats/Weapons/Shields`
(ids `9..20`, `Fileprotection.h:32-45`; gender selection `Sys_players.cpp:469-511`).
The resource formulas are (`Sys_players.cpp:542-566`):

```
hair_resource   = 40*hair_style + 4*hair_color + 61
boots_resource  = 40*boots + 61
armor_resource  = 50*armor + 51
hat_resource    = 10*hat + 91
weapon_resource = 100*weapon + 1
shield_resource = 50*shield + 51
```

and any result `< 101` or `> 10000` is replaced with `0` (not drawn)
(`Sys_players.cpp:554-566`; `MIN_PAPERDOLL_RESOURCE 101` in `0.0.28/Sys_players.cpp:14`).
These are sewn into multi-layer sheets via `PlayerResources::DrawFrontLayer` /
`DrawBackLayer` (`Gfx_player.cpp:85-121`), not displayed as standalone item icons.

### 2.4 Spell/skill icons (`gfx025`)

**Resource id and frame crop (verified).** `SkillValue::icon` is read as raw ESF
`icon` (`Skillvalues.cpp:164`). The icon resource in `gfx025`
(`GfxLibrary_MapIcons = 25`, `Fileprotection.h:50`; EO Studio's default library
name is Spell Icons) is:

```
icon_resource = icon + 100
```

(`Gfx_mapicons.cpp:41`, `Gfx_mapicons.cpp:60`). `IconResource::GetIconRect(frame)` crops a
34x32 frame from a horizontally tiled sheet (`Gfx_icon.cpp:32-43`):

```
if (frame < 0 || frame > 1) frame = 0;
rect = { left: 34*frame, top: 0, right: 34*frame + 34, bottom: 32 }
```

So frame 0 is the normal icon at `(0,0)-(34,32)`; frame 1 is the highlighted icon at
`(34,0)-(68,32)`; any out-of-range frame number falls back to frame 0. This agrees with
`gfx_ids.rs::source_rect(GFX_ICONS)` (`gfx_ids.rs:89-109`). There is **no third/disabled
frame** in the client. "Disabled/unavailable" spell notices use frame 0 (see notification
row below).

**Uses of the two frames (verified):**

| UI location | Destination | Source frame | Blend | Citations |
|---|---|---|---|---|
| Spell panel grid, normal | `(45*grid_x + 207, 52*(grid_y - top_row) + 341)` | `GetIconRect(0)` | source color key | `Gfx_interface.cpp:2294-2321` |
| Spell panel grid, hovered slot | same | `GetIconRect(1)` | source color key | `Gfx_interface.cpp:2306-2313` |
| Spell panel selected info icon | `(134, 344)` | `GetIconRect(0)` | source color key | `Gfx_interface.cpp:2274-2281` |
| Spell panel hover frame | `(45*hover_col + 203, 52*hover_row + 339)` from `control_sheet` (`GetSpellSlotFrameRect(frame_state)`, source `left=49*state, right=left+42, top=442, bottom=478`) | frame_state `1` (or `2` if `hover_alt_frame`) | opaque sheet blit | `Gfx_interface.cpp:2261-2273`, `Gfx_interface.cpp:695-704` |
| Spell panel level bar | `(45*grid_x + 206, 52*row + 379)` from `control_sheet` `GetSpellProgressRect(level)` (`left=0,right=level*0.36,top=405,bottom=411`), only `0 < level <= 100` | n/a | `HalfBlendBlt` | `Gfx_interface.cpp:2323-2325`, `Gfx_interface.cpp:661-671` |
| Dragged spell | `(drag_x - 16, drag_y - 16)`, clipped to screen | `GetIconRect(1)` | `HalfBlendBlt` | `Gfx_interface.cpp:2577-2637` |
| Hotkey bar skill icon | `(slot_x + 10, slot_y + 6)` | frame 0 normal, frame 1 if hovered slot | source color key | `Gfx_game.cpp:2288-2299` |
| Skill learn/train list | `(window_x + 13, window_y + 37*row + 42)` (`+30 - 34/2`, `+58 - 32/2`) | `GetIconRect(0)` | source color key | `Gfx_game.cpp:1822-1832` |
| Hotkey notification, spell | `(x + 17, y + 17)` (`icon_pos+8`, `icon_y+9`) | frame `1` when `status == NotifyStatus_Ready (0)`; frame `0` when `status > 0` (`NotHeld=1`, `NoEffect=2`, `NoMana=3`) | source color key | `Ctrl_notification.cpp:222-234`, `Ctrl_notification.h:4-10` |

Spell-panel grid geometry: 2 visible rows x 8 columns, cell hit test
`col=(x-201)/45`, `row=(y-339)/52`, `row 0..1`, `col 0..7`, `x>201`, `y>333`
(`Ctrl_spells.cpp:159-172`; `SLOT_GRID_CELL_WIDTH 45`, `SLOT_GRID_CELL_HEIGHT 52` in
`Skillvalues.h:14-15`). `hover_alt_frame` is initialized and reset to `0` but no source
line ever sets it to 1 (`Ctrl_spells.cpp:32`, `Ctrl_spells.cpp:210`, `Ctrl_spells.cpp:228`,
`Ctrl_spells.cpp:243`, `Ctrl_spells.cpp:969`), so the `frame_state = 2` branch in
`DrawSpellPanel` is currently unreachable (`Gfx_interface.cpp:2263-2265`; **[inferred]**
from those assignments).

The skill panel (`DrawSkillPanel`, same `gfx025` resource and `GetIconRect`) uses the same
coordinates and frame selection as the spell panel (`Gfx_interface.cpp:2339-2427`).
There is no disabled icon frame or cooldown dimming on the icon itself; the panel only
draws the level progress bar (`Gfx_interface.cpp:2323-2325`, `Gfx_interface.cpp:2416-2418`)
and uses the separate rank/level text (`DrawSpellInfoText`, `Gfx_interface.cpp:2184-2244`).

---

## 3. Spell effects (`gfx024`)

### 3.1 Spell record graphic → effect id → resources (verified)

Let `g = SkillValue::graphic` from the ESF record (`Skillvalues.cpp:165`). Spell-cast
handlers pass `graphic - 1` as the effect id:

- group heal: `group_spell_graphic - 1` (`Packetproces.cpp:1702`, `Packetproces.cpp:1722`);
- targeted heal: `target_spell_graphic - 1` (`Packetproces.cpp:1740`, `Packetproces.cpp:1749`);
- self heal: `self_spell_graphic - 1` (`Packetproces.cpp:1767`, `Packetproces.cpp:1774`);
- player-target attack spell: `attack_spell_graphic - 1` (`Packetproces.cpp:1942`, `Packetproces.cpp:1946`);
- NPC-damaging spell: `npc_spell_graphic - 1` (`Packetproces.cpp:2075-2076`);
- killing spell on NPC: `killing_spell_graphic - 1` (`Packetproces.cpp:2131-2132`).

Thus:

```
effect_id = g - 1
layer_resource_k = 3 * effect_id + 101 + k = 3*g + 98 + k,   k = 0,1,2
```

(`Gfx_mapeffects.cpp:60`; `Gfx_effect.cpp:72`; `gfx_ids.rs:123-147`). `k=0` is base,
`k=1` is blend, `k=2` is solid (`Gfx_effect.cpp:86-90`, `Gfx_effect.h:11-16`).

The `-1` and bounds behaviour differs by entry point:

- `Players::StartEffect` rejects `effect_id < 0 || effect_id >= 240`
  (`Sys_players.cpp:2568-2571`). Spells with `g = 0` therefore pass `-1` and are silently
  ignored for players.
- `Effects::AddEffect` (map/tile effects) rejects `effect_id < 0 || effect_id >= 240`
  (`Sys_effects.cpp:69-72`).
- `Npcs::StartEffect` has no bounds check at all (`Sys_npcs.cpp:772-791`); a `g = 0`
  spell on an NPC passes `-1` into `base_layer[-1]` etc. (**[inferred]** unsafe in
  original; reimplementation should treat `g = 0` as "no effect").
- Non-record paths pass an **effect id directly**, without subtracting one:
  - `EffectPotion` item use: `effect_id` decoded from packet (`Packetproces.cpp:1225-1229`);
  - `OP_EFFECT AC_UPDATE` tile effects: `tile_effect_id` decoded and passed to
    `Effects::AddEffect` (`Packetproces.cpp:1503-1514`);
  - `OP_EFFECT AC_SET` player effects: `player_effect_id` decoded and passed to
    `Players::StartEffect` (`Packetproces.cpp:1516-1524`);
  - hard-coded internal effects use `SpellEffect_*` enum values directly, e.g.
    `SpellEffect_WaterSplash` (`Ctrl_game.cpp:236`, `Packetproces.cpp:1401`),
    `SpellEffect_WarpDepart` (`Packetproces.cpp:1976`),
    `SpellEffect_WarpArrive` (`Packetproces.cpp:4861`),
    `SpellEffect_Vanish` (`Packetproces.cpp:4611`, `Packetproces.cpp:4617`).

Effect-id naming note: `SpellEffect` enumerators are 0-based stored values
(`Sys_magicmap.h:4-40`); `0.0.28/Sys_magicmap.h:4` explicitly comments "stored as the
loaded value - 1". The enum symbol at index 0 is `SpellEffect_None = 0`
(`Sys_magicmap.h:6`), yet `StartEffect(0)` is accepted and mapper entry 0 has all three
layers enabled (`Sys_magicmap.cpp:10-12`). This is a naming quirk, not an early-return
for "no effect" (verified; see open questions for what ESF records use `graphic = 1`).

### 3.2 The three layers, loading, and frame layout (verified)

`EffectResource` owns three surfaces `layer0_surface`, `layer1_surface`, `layer2_surface`
plus shared `sheet_width`/`sheet_height` and `frame_count` fields
(`Gfx_effect.h:12-29`). `EffectGraphics::LoadPendingGraphic` computes the base resource
`3*graphic_id + 101` (`Gfx_mapeffects.cpp:60`); `LoadSurfaces` computes
`effect_index = (base_resource_id - 101) / 3` (`Gfx_effect.cpp:72`), reads
`frame_count = MagicMapper::GetFrameCount(effect_index)` (`Gfx_effect.cpp:74`), and loops
layers `0,1,2` loading only layers whose flag is true
(`Gfx_effect.cpp:79-81`, `Gfx_effect.cpp:83-105`). Each loaded layer is loaded from
resource `base_resource_id + layer` (`Gfx_effect.cpp:83`) and is given source color key
0, `DDCKEY_SRCBLT` (`Gfx_effect.cpp:17-19`, `Gfx_effect.cpp:97-101`). If an enabled
layer's bitmap fails to load, `LoadSurfaces` returns `TPoint(-1,-1)`
(`Gfx_effect.cpp:83-84`), and the wrapper is not marked loaded
(`Gfx_mapeffects.cpp:60-71`).

Layer meanings, as used by the map renderer:

| Layer | Resource offset | Stored surface | Draw position/order | Blend |
|---|---:|---|---|---|
| `layer0` = base | `+0` | `layer0_surface` | Behind the actor (before `DrawPlayer`/`DrawNpc`) | Opaque color-keyed `BlitClipped` |
| `layer1` = blend | `+1` | `layer1_surface` | In front of the actor, after the actor is drawn | `BlitClippedHalfBlend` (`HalfBlendBlt`) |
| `layer2` = solid | `+2` | `layer2_surface` | In front of the actor, after layer1 | Opaque color-keyed `BlitClipped` |

Citations: player behind/front `TMainForm.cpp:1760-1845`, `TMainForm.cpp:1880-1984`;
NPC behind/front `TMainForm.cpp:2001-2075`, `TMainForm.cpp:2106-2188`; map-effect
layer1/layer2 `TMainForm.cpp:2194-2238`; `Gfx_effect.cpp:86-101`.

**Map-tile effect quirk:** `MapEffect` computes `has_base_layer`, `has_blend_layer`,
`has_solid_layer` from the mapper (`Sys_effect.cpp:21-23`), but the map-effect drawing
block tests only `has_blend_layer` and `has_solid_layer` (`TMainForm.cpp:2215-2232`);
`has_base_layer` is never used in rendering (the only references are its declaration
`Sys_effect.h:15` and assignment `Sys_effect.cpp:21`). Therefore a map effect whose only
enabled layer is `layer0` (base) draws nothing on the map; see §3.4/§6.

**Frame layout in each bitmap (`GetFrameRect`):**

```
right = sheet_width
if (sheet_width > 80):
    frame_w = sheet_width / frame_count          // integer division
    rect = { left = frame_w * frame,
             top = 0,
             right = frame_w + frame_w * frame,
             bottom = sheet_height }
else:
    rect = { left = 0, top = 0,
             right = sheet_width, bottom = sheet_height }  // whole narrow sheet
```

(`Gfx_effect.cpp:39-62`). There is no clamp of `frame` to `[0, frame_count-1]`; callers
usually pass the animated frame or the special override frames 3/4 described below.

**Shared sheet dimensions quirk:** inside `LoadSurfaces`, the single fields
`sheet_width`/`sheet_height` are overwritten for each enabled layer in ascending layer
order (`Gfx_effect.cpp:93-96`). Consequently, after loading, `GetFrameRect` uses the
sheet dimensions of the **last enabled layer** (solid `layer2` if enabled, else blend
`layer1`, else base `layer0`) as the crop dimensions for *all three layers*
(`Gfx_effect.cpp:39-59`, `Gfx_effect.cpp:95-96`, `Gfx_effect.cpp:106-107`). Likewise,
`LoadSurfaces` returns the `size` from the last enabled layer with `size.x` divided by
`frame_count` once at the end (`Gfx_effect.cpp:85`, `Gfx_effect.cpp:108-110`), and that
returned size becomes `EffectWrapper::width`/`height` (`Gfx_mapeffects.cpp:60-62`,
`Gfx_mapeffects.cpp:137-150`). A faithful renderer must reproduce this last-layer
selection (and the fact that narrow sheets `sheet_width <= 80` are not divided in
`GetFrameRect`, although the wrapper size *is* divided).

**Layer flags, frame counts, loop counts (verified tables).** `MagicMapper` is a
constructor-filled table for effect ids `0..=33`
(`Sys_magicmap.cpp:8-112`; enum names `Sys_magicmap.h:4-40`). `GetFrameCount` defaults to
4 with overrides (`Sys_magicmap.cpp:119-169`); `GetLoopCount` defaults to 2 with overrides
(`Sys_magicmap.cpp:172-228`). Entries `34..=239` are not assigned in the constructor
(verified: only `0..=33` appear at `Sys_magicmap.cpp:10-111`; their values are
indeterminate in the original object allocated with `new MagicMapper()` at
`TMainForm.cpp:414` — **[inferred]** for a C++ object with user-provided constructor).
A reimplementation should treat ids `34..=239` as unsupported/no layers rather than
relying on that memory.

| `effect_id` | raw graphic `g=e+1` | `SpellEffect` enum symbol | Base | Blend | Solid | Frames `F` | Loops `L` |
|---:|---:|---|---:|---:|---:|---:|---:|
| 0 | 1 | `SpellEffect_None` | T | T | T | 4 | 2 |
| 1 | 2 | `SpellEffect_Hearts` | F | F | T | 4 | 4 |
| 2 | 3 | `SpellEffect_WarpDepart` | F | T | T | 8 | 1 |
| 3 | 4 | `SpellEffect_WarpArrive` | F | F | T | 8 | 1 |
| 4 | 5 | `SpellEffect_Confetti` | F | F | T | 7 | 2 |
| 5 | 6 | `SpellEffect_Sparkles` | F | T | T | 5 | 1 |
| 6 | 7 | `SpellEffect_Pentagram` | T | F | F | 4 | 4 |
| 7 | 8 | `SpellEffect_LargePentagram` | T | F | F | 4 | 4 |
| 8 | 9 | `SpellEffect_WaterSplash` | T | F | F | 6 | 1 |
| 9 | 10 | `SpellEffect_Heal` | F | T | T | 5 | 1 |
| 10 | 11 | `SpellEffect_SmallThunder` | F | F | T | 4 | 2 |
| 11 | 12 | `SpellEffect_Twinkle` | F | F | T | 4 | 8 |
| 12 | 13 | `SpellEffect_UltimaBlast` | T | T | F | 4 | 3 |
| 13 | 14 | `SpellEffect_FireBall` | T | T | F | 6 | 1 |
| 14 | 15 | `SpellEffect_MagicShield` | F | T | T | 6 | 1 |
| 15 | 16 | `SpellEffect_RingFire` | T | F | T | 4 | 3 |
| 16 | 17 | `SpellEffect_IceBlast` | F | T | T | 7 | 1 |
| 17 | 18 | `SpellEffect_EnergyBall` | F | F | T | 7 | 1 |
| 18 | 19 | `SpellEffect_Whirl` | T | T | T | 4 | 2 |
| 19 | 20 | `SpellEffect_Aura` | F | T | F | 5 | 3 |
| 20 | 21 | `SpellEffect_Boulders` | F | F | T | 7 | 1 |
| 21 | 22 | `SpellEffect_Heaven` | T | T | F | 5 | 4 |
| 22 | 23 | `SpellEffect_IceBall` | T | T | F | 6 | 1 |
| 23 | 24 | `SpellEffect_DarkBeam` | T | T | F | 5 | 4 |
| 24 | 25 | `SpellEffect_Vanish` | F | F | T | 4 | 2 |
| 25 | 26 | `SpellEffect_DarkHand` | T | T | F | 5 | 2 |
| 26 | 27 | `SpellEffect_DarkSkull` | T | T | F | 5 | 2 |
| 27 | 28 | `SpellEffect_FireBlast` | F | F | T | 4 | 1 |
| 28 | 29 | `SpellEffect_Tentacles` | F | F | T | 5 | 2 |
| 29 | 30 | `SpellEffect_PowerWind` | T | F | T | 6 | 2 |
| 30 | 31 | `SpellEffect_MagicWhirl` | T | F | T | 15 | 1 |
| 31 | 32 | `SpellEffect_DarkBite` | T | T | F | 6 | 2 |
| 32 | 33 | `SpellEffect_Shell` | T | T | F | 4 | 4 |
| 33 | 34 | `SpellEffect_GreenFlame` | T | T | F | 5 | 1 |

Source for the table: flags `Sys_magicmap.cpp:10-111`; frames `Sys_magicmap.cpp:119-169`
and loops `Sys_magicmap.cpp:172-228`; enum names `Sys_magicmap.h:4-40`.

**Effects missing at least one layer (summary of the same table):**

- All three layers: ids `0`, `18`.
- Base only (no blend, no solid): ids `6, 7, 8`.
- Blend only (no base, no solid): id `19`.
- Solid only (no base, no blend): ids `1, 3, 4, 10, 11, 17, 20, 24, 27, 28`.
- Blend + solid (no base): ids `2, 5, 9, 14, 16`.
- Base + blend (no solid): ids `12, 13, 21, 22, 23, 25, 26, 31, 32, 33`.
- Base + solid (no blend): ids `15, 29, 30`.

A renderer that caches the three candidate resource ids from `gfx_ids.rs` must consult
this flag table; disabled layers are not loaded and their resource ids may not exist.
If an enabled layer fails to load, `LoadSurfaces` aborts the whole effect load
(`Gfx_effect.cpp:83-84`), and after two failed attempts the wrapper frees its resource and
stops retrying (`Gfx_mapeffects.cpp:34-55`).

### 3.3 Frame timing, loops, and duration (verified state machine)

There are three independent but equivalent effect hosts:

1. **Players** (`Player` fields `effect_start`, `effect_running`, `effect_id`,
   `effect_frame`, `effect_last_frame`, `effect_loops_left`,
   `effect_base_layer/effect_blend_layer/effect_solid_layer`; `Sys_player.h` effect fields,
   initialization in `Sys_players.cpp:2568-2589`). `Players::StartEffect` sets
   `effect_start = true`, `effect_running = false`, `effect_frame = 0`,
   `effect_last_frame = GetFrameCount(effect_id) - 2`, `effect_loops_left =
   GetLoopCount(effect_id)`, and the three layer flags (`Sys_players.cpp:2577-2585`).
   `Players::Animate` (`Sys_players.cpp:83-103`):
   ```
   if effect_start:
       effect_start = false
       effect_running = true
       effect_frame = 0
       play effect sound
   if effect_running:
       if effect_frame <= effect_last_frame:
           effect_frame++
       else:
           effect_loops_left--
           effect_frame = 0
           if effect_loops_left <= 0:
               effect_running = false
       redraw = true
   ```
   (`Sys_players.cpp:83-103`).

2. **NPCs** (`Sys_npcs.cpp:354-374` start/animate; initialization in `Sys_npcs.cpp:772-791`).
   The same start/animate/increment/loop-reset logic is used; `Npcs::StartEffect` sets
   `effect_last_frame = GetFrameCount(effect_id) - 2` and
   `effect_loops_left = GetLoopCount(effect_id)` (`Sys_npcs.cpp:772-787`).

3. **Map effects** (`MapEffect`, `Sys_effect.cpp:13-26`; `Effects::Animate`,
   `Sys_effects.cpp:19-47`). Construction sets `frame = 0`, `finished = false`,
   `last_frame = GetFrameCount(effect_number) - 2`, `loops_left =
   GetLoopCount(effect_number)` (`Sys_effect.cpp:13-25`). `Effects::Animate` plays the
   sound once on the first animate (`sound_pending`, `Sys_effects.cpp:29-34`), then:
   ```
   if frame <= last_frame: frame++
   else:
       loops_left--
       frame = 0
       if loops_left <= 0: finished = true
   ```
   (`Sys_effects.cpp:35-43`). Finished map effects are not drawn
   (`TMainForm.cpp:2204`) and are removed later by `Effects::RemoveFinished`
   (`Sys_effects.cpp:50-66`), which is called every `timer_ticks % 40 == 0`
   (`TMainForm.cpp:1433-1439`).

Animation cadence (verified constants): the fast timer is armed with
`timeSetEvent(6, 0, ...)` in 0.3.29K (`TMainForm.cpp:498-503`), and
`HandleMMTimerEvent` runs `players->Animate()`, `effects->Animate()` and
`npcs->Animate()` every 20th fast tick (`TMainForm.cpp:1348-1354`). The nominal
animation-step period is therefore `6 ms * 20 = 120 ms` (**[inferred]** wall clock;
multimedia timer delivery is not exact, but the constants and divisor are verified).

**Actor timing consequence (verified by tracing the cited loop):** because `StartEffect`
sets `effect_start` while `effect_running` is false, the first `Animate` after
`StartEffect` turns the effect on and immediately increments `effect_frame` from `0` to
`1`. Therefore:

- the first rendered frame of a player/NPC effect is frame `1` (frame `0` is not rendered
  on the very first pass);
- the frame sequence for `F` frames (`0..F-1`, `last_frame = F-2`) is
  `1, 2, …, F-1`, then loop reset to `0` (if loops remain), then
  `0, 1, …, F-1`, etc.;
- each loop lasts `F` `Animate` calls, and the total lifetime of an actor effect is
  `L * F` `Animate` calls from the first `StartEffect`-consuming tick until
  `effect_running` becomes false; the last of those calls resets loops and sets
  `effect_running = false` without drawing;
- the number of rendered actor ticks is `L * F - 1` (for example `F=4, L=1` renders
  frames `1,2,3` for 3 ticks and ends on the 4th; `F=4, L=2` renders
  `1,2,3,0,1,2,3` for 7 ticks and ends on the 8th). Nominal visible time is
  `(L*F - 1) * 120 ms` (**[inferred]** wall-clock extrapolation).

**Map-effect timing consequence (verified by tracing):** a `MapEffect` is created with
`frame = 0`, `finished = false`, so it can be drawn at frame `0` immediately if a render
occurs before the next `Effects::Animate`. Its `Animate` call increments `0 -> 1` at once,
then walks `1..F-1`, resets to `0` on loop boundaries, and marks `finished = true` on the
`F`-th `Animate` of its last loop (`Sys_effects.cpp:35-43`). Thus it displays frame 0
before the first animate plus subsequent `Animate` frames, and finishes after `L * F`
`Animate` calls.

### 3.4 Anchoring on tiles and actors (verified)

All effect draw positions are in map-view coordinates (the same coordinates passed to
`BlitClipped*`; add `(9, 8)` for the actual offscreen pixel, `Gfx_game.cpp:132-139`,
`Gfx_game.cpp:410-429`). For a tile `(x, y)` and map scroll offsets `scroll_x`, `scroll_y`:

```
anchor_x = 32*x - 32*y + scroll_x + 309
anchor_y = 16*x + 16*y + scroll_y + 120
dst_x    = anchor_x - effect_size.width / 2
dst_y    = anchor_y - effect_size.height / 2
```

(`TMainForm.cpp:1768-1773` player behind; `TMainForm.cpp:1890-1895` player front;
`TMainForm.cpp:2012-2017` NPC behind; `TMainForm.cpp:2115-2120` NPC front;
`TMainForm.cpp:2209-2214` map effect). `effect_size` is
`EffectGraphics::GetGraphicSize(effect_id)` (`Gfx_mapeffects.cpp:137-150`), whose
`width`/`height` are the last-enabled layer's bitmap dimensions with `width` divided by
`frame_count` (`Gfx_effect.cpp:85-110`, `Gfx_mapeffects.cpp:60-62`). Relative to the
tile origin used by ground items (`tile_screen_x/y` in §1.3), the effect anchor is
`(tile_screen_x + 31, tile_screen_y - 14)` before subtracting half the effect size
(derived arithmetic from `TMainForm.cpp:1620-1622`, `TMainForm.cpp:1769-1773`).

**Walking actors** add the same sprite-animation displacement to the effect rectangle
(`TMainForm.cpp:1774-1796` player behind, `TMainForm.cpp:1896-1918` player front,
`TMainForm.cpp:2018-2044` NPC behind, `TMainForm.cpp:2121-2143` NPC front), using the
actor's `walk_frame` (`wf`) and `walk_direction`:

```
Left:  x += 32 - (8*wf + 8); y += 16 - (4*wf + 4)
Up:    x += 8*wf - 24;       y += 16 - (4*wf + 4)
Right: x += 8*wf - 24;       y += 4*wf - 12
Down:  x += 32 - (8*wf + 8); y += 4*wf - 12
```

**Effect-specific position offsets** (applied after the walking adjustment, identically
to behind and front layers):

| Effect id / enum | Extra offset | Citations |
|---|---|---|
| `13` `FireBall`, `22` `IceBall`, `20` `Boulders` | `y -= 160 - 30 * effect_frame` | player `TMainForm.cpp:1797-1798`, `1799-1800`, `1803-1804`, `1919-1920`, `1921-1922`, `1925-1926`; NPC `TMainForm.cpp:2045-2046`, `2047-2048`, `2051-2052`, `2144-2145`, `2146-2147`, `2150-2151` |
| `17` `EnergyBall` | `y -= 10 * effect_frame` | player `TMainForm.cpp:1801-1802`, `1923-1924`; NPC `TMainForm.cpp:2049-2050`, `2148-2149` |
| `19` `Aura` | `y -= 12` | player `TMainForm.cpp:1805-1806`, `1927-1928`; NPC `TMainForm.cpp:2053-2054`, `2152-2153` |
| `21` `Heaven`, `23` `DarkBeam` | `y -= 114` | **player only**: `TMainForm.cpp:1807-1810`, `1929-1932`; absent from NPC blocks `TMainForm.cpp:2045-2068`, `TMainForm.cpp:2144-2167` |
| `33` `GreenFlame` | `y -= 44` | player `TMainForm.cpp:1811-1812`, `1933-1934`; NPC `TMainForm.cpp:2055-2056`, `2154-2155` |
| `18` `Whirl` | `y -= 10`; then `frame==0: x -= 20`, `frame==1: y += 14`, `frame==2: x += 20`, `frame==3: y -= 14` | player `TMainForm.cpp:1813-1824`, `1935-1946`; NPC `TMainForm.cpp:2057-2068`, `2156-2167` |

**Special frame/flicker handling for `DarkBeam` (23), `Heaven` (21), `Aura` (19) on
players only (verified):**

- Behind `layer0`: the frame used is `effect_loops_left` as an initial test; because
  `effect_loops_left > 0` for every running effect, it becomes `random(2) + 3` (frames
  3 or 4) whenever the effect is running (`TMainForm.cpp:1825-1835`).
- Front `layer1`: `flicker_roll = random(2)`; frame starts at
  `effect_loops_left`, becomes `4` when that is `> 0`, and for `DarkBeam` is replaced by
  `random(2) + 3`; `layer1` is drawn with `BlitClippedHalfBlend` only if
  `flicker_roll > 0 && player.effect_blend_layer` (`TMainForm.cpp:1947-1963`). The normal
  front `else` branch that would draw `layer2` is skipped for these three ids
  (`TMainForm.cpp:1964-1983`). For `Aura` (19) the mapper has only blend enabled anyway
  (`Sys_magicmap.cpp:67-69`); for `Heaven`/`DarkBeam`, `layer2` is disabled in the table
  (`Sys_magicmap.cpp:73-75`, `Sys_magicmap.cpp:79-81`).
- NPCs do not have this special branch: their behind and front blocks always use
  `npc.effect_frame` (`TMainForm.cpp:2069-2073`, `TMainForm.cpp:2168-2184`).

**Draw order on a tile (verified):** players and NPCs are drawn in the same tile loop
(players before NPCs within a tile; `TMainForm.cpp:1738-1990`, `TMainForm.cpp:1991-2193`).
For each player: behind `layer0` is drawn before `DrawPlayer`; after the player sprite
(and an optional weapon slash effect) come front `layer1` (half blend) and `layer2`
(opaque) (`TMainForm.cpp:1760-1849`, `TMainForm.cpp:1880-1984`). For each NPC: behind
`layer0`, then `DrawNpc`, then front `layer1` and `layer2` (`TMainForm.cpp:2001-2101`,
`TMainForm.cpp:2106-2188`). Map effects (`MainForm->effects`) are drawn after players and
NPCs, in their sorted list order, before masks/walls/tops (`TMainForm.cpp:2194-2252`);
`Effects::AddEffect` sorts by `y` then `x` with the same stable-for-equal-coordinates
bubble sort (`Sys_effects.cpp:69-98`).

### 3.5 Blend mode per layer and exact blend formula (verified)

- **`layer0` (base) and `layer2` (solid):** `BlitClipped` → DirectDraw `BltFast(...,
  DDBLTFAST_SRCCOLORKEY | DDBLTFAST_WAIT)` (`Gfx_game.cpp:410-429`, `Gfx_game.cpp:422-423`).
  The surfaces were created with color key low=0/high=0 (`Gfx_effect.cpp:17-19`) and
  assigned `SetColorKey(DDCKEY_SRCBLT, color_key)` (`Gfx_effect.cpp:101`). Thus exact
  black (pixel value 0) is transparent and every other source pixel overwrites the
  destination; there is **no alpha or additive blending** on these layers.
- **`layer1` (blend):** `BlitClippedHalfBlend` → `ExtBlts::HalfBlendBlt`
  (`Gfx_game.cpp:364-390`; `Gfx_alpha.cpp:2942-3186`). It is a hand-written 50/50
  average of source and destination per pixel with black keyed out; it is **not**
  additive and does not use an alpha channel. Exact per-format behaviour:
  - 555 packed pairs (`Gfx_alpha.cpp:2965-3017`): for each 32-bit pair, if the source
    pair is nonzero, replace any zero 16-bit half with the destination half, then
    `dest = ((dest & 0x7BDE7BDE) >> 1) + ((src & 0x7BDE7BDE) >> 1)`; odd trailing
    16-bit pixel uses mask `0x7BDE` (`Gfx_alpha.cpp:3001-3013`). The mask clears each
    channel's LSB before shifting, so there is no cross-channel carry.
  - 565 packed pairs (`Gfx_alpha.cpp:3018-3070`): same zero-half substitution, then
    `dest = ((dest & 0xF7DEF7DE) >> 1) + ((src & 0xF7DEF7DE) >> 1)` (source literal is
    `-136382498`, equal to `0xF7DEF7DE` in 32-bit signed arithmetic); odd 16-bit pixel
    uses mask `0xF7DE` (`Gfx_alpha.cpp:3047-3063`).
  - Generic 16-bit (`pixel_format == 16`, `Gfx_alpha.cpp:3071-3132`): builds
    `half_mask` from `Rmask & (Rmask << 1)` ORed with the same for G and B masks (as
    `short`), packs it into two 16-bit halves, and averages with that mask
    (`Gfx_alpha.cpp:3085-3092`, `Gfx_alpha.cpp:3108-3110`); zero source half is replaced
    from destination (`Gfx_alpha.cpp:3104-3107`).
  - 24-bit (`Gfx_alpha.cpp:3133-3161`) and 32-bit (`Gfx_alpha.cpp:3162-3186`): if the
    source pixel's RGB bits are nonzero, `dest = ((dest & 0xFEFEFE) >> 1) +
    ((src & 0xFEFEFE) >> 1)` per byte/masked lanes; `src == 0` leaves destination
    untouched (`Gfx_alpha.cpp:3145-3148`, `Gfx_alpha.cpp:3174-3177`). For 32-bit only
    RGB bytes are blended; the fourth byte is carried through (`Gfx_alpha.cpp:3176-3178`).
  In all formats the effective operation is `floor(src_channel/2) +
  floor(dst_channel/2)` per channel (with LSB-of-channel dropped by the masks), source
  black transparent.
- **Emote/alpha path** (`BlitClippedAlpha` → `AlphaBlt`) is a different formula used for
  emote bubbles and status icons, not for effect layers; see §4.1. `AlphaBlt` clamps
  `alpha` to `0..255` (`Gfx_alpha.cpp:2649-2652`) and generally computes
  `dest = ((src - dest) * alpha >> 8) + dest` per channel (with packed-555/565 bias
  `0x400040` and `alpha_pair = alpha/4 | (alpha/4 << 16)` rounding,
  `Gfx_alpha.cpp:2679-2711`, `2754-2786`, and the direct per-channel formulas for
  16/24/32-bit at `Gfx_alpha.cpp:2836-2845`, `2875-2878`, `2913-2917`), leaving
  destination unchanged when source pixel is 0
  (`Gfx_alpha.cpp:2688-2689`, `2826-2827`, `2866`, `2904`).

`BlitClipped`/`BlitClippedHalfBlend`/`BlitClippedAlpha` all skip a blit outside the
620x300 view and clip the source rect via `ClipSourceRect`
(`Gfx_game.cpp:333-429`, `Gfx_game.cpp:2893-2917`).

### 3.6 Heal vs damage and other spell-type differences (verified)

Effect drawing itself is driven only by `effect_id`, layer flags, frame number and the
fixed offsets above; no drawing branch tests the spell record's `type`
(`TMainForm.cpp:1738-2238`; `Gfx_game.cpp`/`Gfx_interface.cpp` take only `effect_id`/icon
ids). The differences between heal and damage spells happen in the packet handlers and
accompanying UI:

- Heal spells (`SkillValue::type == 0`) are the only spells handled by
  `OP_MAGIC AC_GROUP`, `AC_TARGET` and `AC_SELF`; those handlers guard on
  `!spell_type->type`, compute `graphic - 1`, call `StartEffect`, and call
  `ShowDamage(..., true)` (heal row/flag) plus `ShowHealthBar`
  (`Packetproces.cpp:1699-1777`). `AC_TARGET` and `AC_SELF` require the decoded heal
  amount `> 0` before starting the effect (`Packetproces.cpp:1743-1752`,
  `Packetproces.cpp:1770-1777`); `AC_GROUP` starts the effect for every target in the
  packet loop (`Packetproces.cpp:1717-1728`).
- Damage/attack spells (`type == 1`) start from attack-style packets, e.g. player-target
  `AC_CAST` (`Packetproces.cpp:1932-1948`), NPC spell result
  (`Packetproces.cpp:2075-2078`) and kill spell (`Packetproces.cpp:2131-2135`), calling
  `ShowDamage(..., false)` (damage style, not heal). `ShowDamage` stores the `heal` flag
  and later chooses the sprite row (`Sys_players.cpp:2508-2530`;
  `Gfx_global_sprites.cpp:1152-1172`; `Gfx_interface.cpp:324-348`; see §4.4).
- Bard (`type == 2`) opens the musician window instead of starting an effect
  (`Ctrl_spells.cpp:833-843`); Discover (`type == 3`) is handled as a target/discover
  spell and has no special map effect in `UseSpell` (`Ctrl_spells.cpp:844-846`).
- Some hard-coded effects are independent of spell records: `WaterSplash` (id 8) on
  splash tiles/water attacks (`Ctrl_game.cpp:234-237`, `Pathfinder.cpp:252-255`),
  `Vanish` (id 24) on hide/unhide (`Packetproces.cpp:4606-4618`), and warp effects
  (§4.2).

Because `SpellEffect_Heal` is simply mapper id 9 (`Sys_magicmap.h:15`,
`Sys_magicmap.cpp:37-39`), a spell with raw graphic `10` would use resources
`128/129/130` with base disabled, blend+solid enabled, 5 frames, 1 loop. A damage spell
with the same raw graphic would play identically; only its damage-number style and
trigger path differ.

---

## 4. Other map effects

### 4.1 Emotes

**Network trigger and ID map (verified).** `OP_EMOTE AC_SET` reads `player_id` (2 bytes)
and `emote_id` (1 byte) and only accepts `0 < emote_id < 15`
(`Packetproces.cpp:2766-2772`). `Players::StartEmote` stores the emote and assigns
`emote_first_frame` from a fixed table with four sheet frames per emote (`Sys_players.cpp:2617-2663`;
`EMOTE_FRAME_COUNT 3` in `Sys_player.h:16`). The table is:

| `emote_id` | `emote_first_frame` | Bubble frame index `first_frame + frame - 1` for frame `0,1,2,3` | Face strip index (`emote_id - 1`) |
|---:|---:|---|---:|
| 1 | 1 | 0,1,2,3 | 0 |
| 3 | 5 | 4,5,6,7 | 2 |
| 6 | 9 | 8,9,10,11 | 5 |
| 5 | 13 | 12,13,14,15 | 4 |
| 8 | 17 | 16,17,18,19 | 7 |
| 4 | 21 | 20,21,22,23 | 3 |
| 7 | 25 | 24,25,26,27 | 6 |
| 2 | 29 | 28,29,30,31 | 1 |
| 10 | 33 | 32,33,34,35 | 9 |
| 9 | 37 | 36,37,38,39 | 8 |
| 11 | 41 | 40,41,42,43 | 10 |
| 12 | 45 | 44,45,46,47 | 11 |
| 13 | 49 | 48,49,50,51 | 12 |
| 14 | 53 | 52,53,54,55 | 10 (because `emote_id` field is remapped to 11, see below) |
| 15 | 57 | 56,57,58,59 | 14 |

(`Sys_players.cpp:2624-2662`). The first-frame values are in the client's non-monotonic
order shown above (verified lines). `emote_id == 14` is changed in the player field to
`11` before the face lookup (`Sys_players.cpp:2626-2628`) while the local `emote_id`
continues to select `emote_first_frame = 53` (`Sys_players.cpp:2658-2659`). Emote `13` is
used by level-up (`Sys_players.cpp:337-348`); emote `15` is used internally when the
player attacks with weapon 49 or 50 on attack frame 1 (`Sys_players.cpp:265-270`).
`Ctrl_game.h:4-17` lists named emotes `1..11,14`; the network filter accepts `1..14`
(`Packetproces.cpp:2771`).

**On-character face overlay (verified).** When emote assets load, the client builds a
143x14 `emote_strip` surface (`Gfx_player.cpp:25-46`) by copying the 143x14 face strip
for the player's gender/skin from the body face sheet (`BodyBitmap_FaceSheet = 108` in
`GfxLibrary_CharacterBodies = 8`, `Gfxprotection.h:87-97`, `Gfxprotection.cpp:923-939`)
at `top = 168*gender + 14*skin`, `bottom = top + 14`
(`Gfx_global_sprites.cpp:250-258`), then overwriting each of 11 13x14 face cells
(`for face_index = 0; face_index < 11; face_index++`) with the 13x14 `emote_buffer`
containing the player's armor/hair/hat layers (`Sys_players.cpp:1550-1574`;
`Gfx_emotebuffer.cpp:9-31`; layer offsets `Sys_players.cpp:1553-1563`). During
`DrawPlayer`, if `player.emoting`, the front-facing directions
(`FacingDirection_Down` or `FacingDirection_Right`) draw a 13x14 face patch from
`emote_strip` using `GetEmoteFaceRect(player.emote_id - 1)` =
`(13*idx, 0, 13*idx + 13, 14)` (`Gfx_player.cpp:226-235`) only in the floor-sit,
chair-sit and standing-idle branches (`Gfx_global_sprites.cpp:1009-1024`,
`Gfx_global_sprites.cpp:1076-1090`, `Gfx_global_sprites.cpp:1135-1148`). The destination
rect is:
- floor-sit: `left = direction/3 + screen_x + 2`, `top = screen_y + 17 - gender + 5`
  (`Gfx_global_sprites.cpp:1018-1021`);
- chair-sit: same x, `top = screen_y + 17 - gender`
  (`Gfx_global_sprites.cpp:1084-1087`);
- standing: same x, `top = screen_y + 3 - gender`
  (`Gfx_global_sprites.cpp:1142-1145`);
where `screen_x/y` are the player sprite origin with view offsets (`Gfx_global_sprites.cpp:464-465`).
Because `emote_strip` has only 11 frames (143/13), indices `>= 11` (emote ids 12, 13,
15) address `left >= 143` outside the strip (`Gfx_player.cpp:227-235`,
`Gfx_players` assembly `Sys_players.cpp:1566-1572`); behaviour is an out-of-range source
rect in the original (**[inferred]**; see open questions).

**Floating emote bubble above the actor (verified).** `emote_sheet` is loaded from
`InterfaceBitmap_EmoteSheet = 138` in `gfx002` (`INTERFACE_GFX_FILE 2`,
`Gfxprotection.h:51-52`, `Gfxprotection.h:141`, `Gfxprotection.cpp:626-647`), allocated
3000x50 = 60 frames of 50x50 (`Gfx_interface.cpp:147-150`). `GetWideIconRect(frame)` is:

```
rect = { left = 50*frame, top = 0, right = 50*frame + 50, bottom = 50 }
```

(`Gfx_interface.cpp:1056-1065`). `Player::DrawEmote()`:

```
screen_x = 32*x - 32*y + scroll_x + 306 - 22       // = +284
screen_y = 16*x + 16*y + scroll_y + 90 - 48        // = +42
if shaking: screen_x += shake_offset
pos = GetAnimatedPosition(screen_x, screen_y)
src = GetWideIconRect(emote_first_frame + emote_frame - 1)
if emote_step < 2:  BlitClippedAlpha(pos, emote_sheet, src, 170)
if emote_step == 2: BlitClippedAlpha(pos, emote_sheet, src, 150)
if emote_step == 3: BlitClippedAlpha(pos, emote_sheet, src, 130)
```

(`Sys_player.cpp:274-293`; `GetAnimatedPosition` adds walking/jumping displacement,
`Sys_player.cpp:148-272`). `DrawNameLabel` calls `DrawEmote()` only when the player has
no health bar/damage number showing, is `emoting`, is visible (or is the local player),
and is not walking or jumping (`Gfx_global_sprites.cpp:1344-1358`). `BlitClippedAlpha`
goes through `AlphaBlt` with the alpha formulas in §3.5 (`Gfx_game.cpp:333-361`;
`Gfx_alpha.cpp:2640-2938`).

**Emote timing (verified state machine + inferred wall clock).** `Players::Animate`
(`Sys_players.cpp:60-82`):

```
if emote_start && emote_sheets_loaded:
    emote_start = false
    emote_frame = -1
    emote_step = 0
    emoting = true
if emoting:
    if emote_frame < emote_frame_count: emote_frame++   // count = 3
    else: emote_frame = 0
    if emote_step <= 6: emote_step++
    else: emote_step = 0; emoting = false
    if emote_frame_count > 0 || !emote_step: redraw = true
```

Tracing from the first consuming `Animate` (call it A):

- A: `emote_step` becomes 1, `emote_frame` becomes 0 → step 1 draws frame index
  `first_frame - 1` with alpha 170.
- B: step 2, frame 1 → draws with alpha 150.
- C: step 3, frame 2 → draws with alpha 130.
- D: step 4, frame 3 → `DrawEmote` draws nothing (its only branches are `<2`, `==2`,
  `==3`).
- E: step 5, frame 0 → draws nothing.
- F: step 6, frame 1 → draws nothing.
- G: step 7, frame 2 → draws nothing (`emoting` is still true).
- H: step was 7 > 6 → step 0, `emoting=false`; draws nothing.

Thus the bubble is visibly drawn for 3 animation ticks (nominal 3 * 120 ms = 360 ms
**[inferred]** from `timeSetEvent(6)` and the 20-tick divisor, `TMainForm.cpp:498-503`,
`TMainForm.cpp:1348-1354`), and the `emoting` state lasts 8 `Animate` calls from
consumption to clear (A through H; visible on A-C, invisible on D-G, cleared on H). The
fourth sheet frame (`emote_frame == 3`) is never visible in this schedule. This matches
the source logic in `Sys_player.cpp:281-292` and `Sys_players.cpp:60-82`.

### 4.2 Warp and teleport

**Warp/teleport map effects (verified):**

- When a player leaves with `leave_kind == 2`, the client adds a **map** effect
  `SpellEffect_WarpDepart` (effect id `2`) at the player's last tile:
  `MainForm->effects->AddEffect(leaving_x, leaving_y, SpellEffect_WarpDepart)`
  (`Packetproces.cpp:1963-1977`; enum `Sys_magicmap.h:8`). Mapper row 2 has
  base=false, blend=true, solid=true, `F=8`, `L=1` (`Sys_magicmap.cpp:16-18`,
  `Sys_magicmap.cpp:122-123`, `Sys_magicmap.cpp:177-178`). Resources are
  `3*2 + 101 = 107` base (not loaded), `108` blend, `109` solid. As a map effect, only
  layers 1 and 2 are drawn (base is not drawn, §3.2), at the tile anchor with frame
  `map_effect.frame` (`TMainForm.cpp:2194-2238`); the map effect is drawn at frame 0
  before its first animate and completes after 8 animate calls (`Sys_effects.cpp:35-43`).
- On a map switch packet `OP_MAP AC_UPDATE` with `warp_kind == 2`, the client reads a
  1-byte `warp_effect`; after clearing players/effects/NPCs/items and loading the new
  map, if `warp_effect == 2` it calls
  `players->StartEffect(local_player_id, SpellEffect_WarpArrive)` (`Packetproces.cpp:4835-4861`;
  enum id `3`, `Sys_magicmap.h:9`). Mapper row 3 has base=false, blend=false, solid=true,
  `F=8`, `L=1` (`Sys_magicmap.cpp:19-21`, `Sys_magicmap.cpp:124-125`,
  `Sys_magicmap.cpp:179-180`), resources `3*3 + 101 = 110` base (not loaded), `111`
  blend (not loaded), `112` solid. So `WarpArrive` is an actor effect with only the opaque solid
  layer drawn after the actor, frames 0..7 sequence as in §3.3. Newly appearing players
  with arrival type 2 also get `pending_effect = 3` (`Sys_players.cpp:1850-1854`), which
  starts the same `WarpArrive` effect on the next `Animate` (`Sys_players.cpp:104-118`).
- Using a teleport item (`EifItemType_Teleport = 4`) sends the use and, in the server
  reply path, stores the map packet data, calls `map->StartWarpTimeout()`, cancels the
  path finder, and immediately calls `AcceptPendingWarp()` if the view is not scrolling
  (`Packetproces.cpp:1271-1279`; item type logic `Ctrl_inventory.cpp:301-317`). There is
  no separate teleport graphic effect; it uses the same warp flow (`WarpArrive` only if
  the later map-switch packet's `warp_effect == 2`, `Packetproces.cpp:4860-4861`).
  While `warp_pending` or `loading_map` is true, the map viewport is replaced by
  `RenderGame_MapLoadScreen`: the map view is cleared with the view fill colour and only
  the HUD bars/frame and optional loading box/text are drawn
  (`TMainForm.cpp:1480-1482`, `TMainForm.cpp:3412-3470`).
- Map warp tiles / scroll transitions: `MapController::Animate` scrolls the view in
  `scroll_step` values `1..4`; it computes `scroll_offset_x/y` and `scroll_shift_x/y`
  from direction and step, increments `scroll_step` while `<= 3`, and when step exceeds
  3 resets to `scrolling=false` and calls `AcceptPendingWarp()`
  (`Mapprotection.cpp:1142-1197`). Nominal four-step scroll duration is 4 * 120 ms =
  480 ms **[inferred]** from the animate cadence. `StartWarpTimeout()` sets
  `warp_timeout = 20` (`Mapprotection.cpp:674-676`), which is decremented once per
  `MapController::Animate` (`Mapprotection.cpp:1126-1140`), giving a nominal 20 * 120 ms
  = 2.4 s timeout **[inferred]**.
- Other warp-adjacent effects: `SpellEffect_WaterSplash` (id 8) is started on actors on
  splash tiles or entering water (`Ctrl_game.cpp:234-237`, `Ctrl_game.cpp:348-353`,
  `Pathfinder.cpp:252-255`), and `SpellEffect_Vanish` (id 24) on hide/unhide
  (`Packetproces.cpp:4606-4618`, mapper row 24 solid-only, `Sys_magicmap.cpp:82-84`).

### 4.3 Level-up (verified)

`Players::StartLevelUpEffect(player_id)` only sets `level_up_pending = true`
(`Sys_players.cpp:2607-2615`). In `Players::Animate`, once the player has no
`walk_start`, `walking`, `jump_start`, `jumping`, `attack_start`, `attacking`,
`cast_start`, `casting`, `emote_start` or `emoting`, the pending flag is cleared, the
level-up sound is played, actions are briefly blocked, and the client starts an emote
with `emote_id = 13`, `emote_first_frame = 49`, `emote_frame_count = 3`
(`Sys_players.cpp:336-349`). Level-up is therefore rendered with the emote system (§4.1):
the floating bubble is sheet frames `first_frame + frame - 1` = `48,49,50,51` of
`gfx002` resource `138` (`Sys_players.cpp:2656-2657`, `Gfx_interface.cpp:1056-1065`,
`Gfxprotection.h:52`, `Gfxprotection.h:141`), 50x50, with alpha 170/150/130 on emote
steps 1/2/3, and the on-character face lookup uses `emote_id - 1 = 12` (outside the
11-frame 13x14 strip; see §4.1/open questions). It is triggered from level-gain paths
such as item `ExpReward` use (`Packetproces.cpp:1247-1251`), kill confirmation
(`Packetproces.cpp:2158-2159`), and character confirmation (`Packetproces.cpp:1284-1285`).

### 4.4 Damage/miss numbers (brief, verified)

`ShowDamage(player_id, amount, heal)` sets `damage_digits = length(IntToStr(amount))` if
`amount >= 0`, `damage_start = true`, `damage_shown = false`, `damage_timer = 8`,
`damage_amount = amount`, `damage_heal = heal` (`Sys_players.cpp:2508-2530`; NPC version
`Sys_npcs.cpp:718-740`). In `Animate`, `damage_start` becomes `damage_shown = true` when
`damage_timer > 0`; then `damage_shown` decrements `damage_timer` each animate and clears
`damage_shown` when `damage_timer <= 0` (`Sys_players.cpp:299-335`; NPC
`Sys_npcs.cpp:443-479`). On the first `Animate` after `ShowDamage`, `damage_start`
sets `damage_shown = true` and the same pass immediately decrements `damage_timer` from 8
to 7; it then decrements through 6..0, clearing `damage_shown` when it reaches 0. Thus
the number is visible for 7 animation ticks (timer values 7..1; nominal 840 ms
**[inferred]**) and rises because every y coordinate adds `2 * damage_timer`
(`Gfx_global_sprites.cpp:1152-1172`; `Gfx_global_npcs.cpp:256-275`).

Digits and miss glyph come from `hud_sheet` (`InterfaceBitmap_HudSheet = 158` in `gfx002`,
`Gfxprotection.h:68`, `Gfxprotection.cpp:653`):

- `GetDamageDigitRect(style, digit)`: clamps `style > 4` to `0`; returns
  `left = 9*digit + 40`, `right = left + 9`, `top = 12*style + 28`,
  `bottom = top + 10` (`Gfx_interface.cpp:324-335`).
- `GetMissRect(kind)`: clamps `kind > 4` to `0`; returns
  `left = 132`, `right = 161`, `top = 12*kind + 28`, `bottom = top + 10`
  (`Gfx_interface.cpp:337-348`).
- `style`/`kind` is the `heal` argument passed to `ShowDamage`: `0` for damage,
  `1` for heal (`Packetproces.cpp:1750`, `Packetproces.cpp:1947`; other callers pass
  values such as `2`/`3` for other rows, e.g. `Packetproces.cpp:1169`, `1549`).
- When `amount <= 0 && !heal`, the miss rect is drawn instead of digits
  (`Gfx_global_sprites.cpp:1154-1159`; NPC `Gfx_global_npcs.cpp:259-264`).
- Player digit placement (standing branch): `x = screen_x - 5 - 8*digits/2 + 8*i`
  for 1-based digit index `i`, `y = 2*damage_timer + screen_y - 52 - 2*gender`
  (`Gfx_global_sprites.cpp:1162-1170`); other pose branches use the same formula with
  pose-specific base offsets (`Gfx_global_sprites.cpp:627-677`, `707-724`, `815-867`,
  `939-981`, `1028-1048`, `1094-1114`). NPC placement uses
  `x - 4 - 8*digits/2 + 8*i`, `y = 2*damage_timer + label_y - 82` relative to the NPC's
  label anchor (`Gfx_global_npcs.cpp:189-190`, `Gfx_global_npcs.cpp:256-275`). All are
  `BlitClipped` source-color-key blits from `hud_sheet`.

---

## 5. 0.0.28 vs 0.3.29K differences

All comparisons below are between `0.0.28/` (`/client/game/`) and the 0.3.29K files.

### 5.1 Rendering formulas that are identical (verified)

- Item ground/inventory resource formulas: old `2*graphic_id + 101` / `+102`
  (`0.0.28/Gfx_mapitems.cpp:103`, `0.0.28/Gfx_mapitems.cpp:132`) equal new
  `Gfx_mapitems.cpp:83`, `Gfx_mapitems.cpp:123`.
- Gold thresholds `>1, >99, >9999, >99999` with ids `134..138`: old
  `0.0.28/TMainForm.cpp:1158-1171` equals new `TMainForm.cpp:1660-1673`.
- Ground item anchor `screen_x + 32 - w/2`, `screen_y + 16 - h/2`: old
  `0.0.28/TMainForm.cpp:1177-1182` equals new `TMainForm.cpp:1679-1688`.
- Spell icon resource `icon + 100` and two 34x32 frames: old
  `0.0.28/Gfx_mapicons.cpp:82`, `0.0.28/Gfx_icon.cpp:38-48` equals new
  `Gfx_mapicons.cpp:60`, `Gfx_icon.cpp:33-43` (old method is named `GetFrameRect`, new
  `GetIconRect`; both use `left = 34 * frame`, `right = left + 34`, `top = 0`,
  `bottom = 32`, clamp frame outside `0..1` to `0`).
- Effect resource base/layer loading and frame/loop tables are identical: old
  `0.0.28/Gfx_mapeffects.cpp:74` (`3*graphic_id + 101`) and
  `0.0.28/Sys_magicmap.cpp:13-232` match new `Gfx_mapeffects.cpp:60` and
  `Sys_magicmap.cpp:8-228`. Old `0.0.28/Gfx_effect.cpp:39-64` (`GetFrameRect`,
  `sheet_width > 80` split) matches new `Gfx_effect.cpp:39-62`; old layer selection
  `0.0.28/Gfx_effect.cpp:81-83` matches new `Gfx_effect.cpp:79-81`; old color key
  `0.0.28/Gfx_effect.cpp:15-19,231-236` matches new `Gfx_effect.cpp:17-19,101`.
- Effect position formulas, walking offsets, and effect-specific offsets are the same
  code in old `0.0.28/TMainForm.cpp:1251-1465` (player) and
  `0.0.28/TMainForm.cpp:1484-1651` (NPC), `0.0.28/TMainForm.cpp:1657-1690` (map) and new
  `TMainForm.cpp:1760-1984`, `TMainForm.cpp:2001-2188`, `TMainForm.cpp:2194-2238`.
- Paperdoll slot drawing and slot-offset math are the same: old
  `0.0.28/Gfx_game.cpp:268-283` (`GetPaperdollSlotOffset`), old
  `0.0.28/Gfx_game.cpp:1875-1980` (`DrawPaperdollWindow`) match new `Gfx_game.cpp:314-331`,
  `Gfx_game.cpp:2094-2177` (new only factors repeated `BltFast` calls into `DrawSubItem`,
  `Gfx_game.cpp:2077-2090`).
- Spell-panel icon placement, normal/hover frames and progress bar are the same: old
  `0.0.28/Gfx_interface.cpp:2425-2510` uses `GetFrameRect(0/1)` at `45*col+207`,
  `52*row+341`, and `HalfBlendBlt` progress at `45*col+206`, `52*row+379`, matching new
  `Gfx_interface.cpp:2248-2337` with `GetIconRect(0/1)`.
- Emote sheet frame geometry, bubble position, alpha values and face-strip geometry are
  the same: old `0.0.28/Sys_player.cpp:292-313` matches new `Sys_player.cpp:274-293`;
  old `0.0.28/Gfx_interface.cpp:1171-1180` matches new `Gfx_interface.cpp:1056-1065`;
  old `0.0.28/Gfx_player.cpp:364-373` matches new `Gfx_player.cpp:226-235`; old face
  draw branches `0.0.28/Gfx_sprites.cpp:1145-1159` match new
  `Gfx_global_sprites.cpp:1009-1024`.

### 5.2 Actual differences relevant to rendering/resource behaviour (verified)

1. **Inventory grid width changed from 14 to 17 columns.**
   - 0.0.28: bounds `col <= 13` / `cell_col <= 13`
     (`0.0.28/Ctrl_inventory.cpp:440`, `0.0.28/Ctrl_inventory.cpp:720`,
     `0.0.28/Ctrl_inventory.cpp:950`); first-free-cell loop `k < 14 - extra_cols`
     (`0.0.28/Ctrl_inventory.cpp:1388-1390`); hover highlight bound
     `extra_columns + hover_column <= 13` (`0.0.28/Gfx_interface.cpp:2646`).
   - 0.3.29K: bounds `col <= 16` / `grid_col <= 16`
     (`Ctrl_inventory.cpp:756`, `Ctrl_inventory.cpp:1048`); free-cell loop
     `try_col <= 16 - extra_cols` (`Ctrl_inventory.cpp:1816`); hover bound
     `hover_col + last_col <= 17` (`Gfx_interface.cpp:2458`).
   - The cell size 26, origin `(114,339)`, item blit position and no-centering rule are
     unchanged (`0.0.28/Gfx_interface.cpp:2662-2669` vs new `Gfx_interface.cpp:2474-2483`).
     (**[inferred]**: the visible inventory panel is wider in 0.3.29K; the client's
     `17`-stride saved-slot layout also follows the 17-column count, new
     `Ctrl_inventory.cpp:1556-1578`, `Ctrl_inventory.cpp:1860-1870`,
     `Ctrl_inventory.cpp:1899-1902`.)

2. **Fast timer period and animation divisor changed, while the nominal animation-step
   interval stayed 120 ms.**
   - 0.0.28: `timeSetEvent(12, 0, ...)` (`0.0.28/TMainForm.cpp:320`), animations every
     `timer_ticks % 10 == 0` (`0.0.28/TMainForm.cpp:682-688`) → nominal
     `12 ms * 10 = 120 ms` per animation step (**[inferred]** wall clock).
   - 0.3.29K: `timeSetEvent(6, 0, ...)` (`TMainForm.cpp:498-503`), animations every
     `timer_ticks % 20 == 0` (`TMainForm.cpp:1348-1354`) → nominal
     `6 ms * 20 = 120 ms` (**[inferred]** wall clock). `SLOW_UPDATE_INTERVAL` is 20 in
     both (`0.0.28/TMainForm.cpp:66`, `Tmainform.h:65`) but the 0.3.29K removal check is
     `timer_ticks % 40 == 0` (`TMainForm.cpp:1433-1439`) vs old
     `timer_ticks % SLOW_UPDATE_INTERVAL == 0` (`0.0.28/TMainForm.cpp:749-755`); both
     yield a nominal 240 ms cleanup interval.

3. **Resource-load failure handling and cache lifetimes differ.**
   - 0.0.28 item/effect loads fail only when `width != -1 && height != 1` is false
     (`0.0.28/Gfx_mapitems.cpp:106`, `0.0.28/Gfx_mapitems.cpp:135`;
     `0.0.28/Gfx_mapeffects.cpp:77`), and retry indefinitely on failure; old spell icons
     mark `is_loaded = true` unconditionally after `LoadSurface`
     (`0.0.28/Gfx_mapicons.cpp:82-83`), ignoring the returned size.
   - 0.3.29K retries a failed load at most twice, then sets `idle_ticks = 250`, frees the
     resource and decrements the pending count (`Gfx_mapitems.cpp:69-76`,
     `Gfx_mapitems.cpp:109-116`, `Gfx_mapicons.cpp:47-54`, `Gfx_mapeffects.cpp:47-54`);
     success tests only `size.x == -1` (`Gfx_mapitems.cpp:86-87`,
     `Gfx_mapitems.cpp:126-127`, `Gfx_mapicons.cpp:61-62`,
     `Gfx_mapeffects.cpp:63-64`).
   - Purge thresholds are frame counters in 0.3.29K rather than old `idle_ticks` ages:
     old map items purge at `idle_ticks >= 40` / sub-items `>= 50`
     (`0.0.28/Gfx_mapitems.cpp:161,176`), old effects at `>= 120`
     (`0.0.28/Gfx_mapeffects.cpp:101`), old icons never purge
     (`0.0.28/Gfx_mapicons.cpp:94-96`); new map items purge at `unfetched_frames >= 2000`
     / sub-items `>= 3000` (`Gfx_mapitems.cpp:155,169`), effects at `>= 1000`
     (`Gfx_mapeffects.cpp:90`), icons still never purge (`Gfx_mapicons.cpp:78-80`).
   - Old effect `LoadSurfaces` tracked per-layer `size.width/height` and color-keyed each
     layer when `size.width > 0` (`0.0.28/Gfx_effect.cpp:121-126,229-237`); new divides
     `size.x` once after the layer loop (`Gfx_effect.cpp:108-110`) and calls `SetColorKey`
     only inside the successful `BeginDraw` branch (`Gfx_effect.cpp:97-101`). Old
     `LoadSurfaces` left `size` uninitialized if no layer was enabled
     (`0.0.28/Gfx_effect.cpp:68-73`); new initializes `size.x = size.y = -1`
     (`Gfx_effect.cpp:75-76`).

4. **Library/vault and wrapper plumbing changed (no pixel change).** 0.0.28 opens and
   closes `.egf` modules with `LoadLibraryA`/`FreeLibrary` and keeps a `preload` flag
   (`0.0.28/Gfx_mapitems.cpp:10-45`, `0.0.28/Gfx_mapicons.cpp:9-41`,
   `0.0.28/Gfx_mapeffects.cpp:9-27`); 0.3.29K uses `gfx_vault->OpenLibrary`
   (`Gfx_mapitems.cpp:63,103`, `Gfx_mapicons.cpp:41`, `Gfx_mapeffects.cpp:41`). Old
   icon/item/effect `GetGraphic` returned a wrapper by value and could dereference an
   end iterator when absent (`0.0.28/Gfx_mapitems.cpp:254-266`,
   `0.0.28/Gfx_mapicons.cpp:119-131`, `0.0.28/Gfx_mapeffects.cpp:133-145`); new returns a
   pointer or `0` (`Gfx_mapitems.cpp:283-310`, `Gfx_mapicons.cpp:104-117`,
   `Gfx_mapeffects.cpp:123-135`). 0.0.28's `Gfx_icon::LoadSurface` manually draws via
   canvas/BitBlt (`0.0.28/Gfx_icon.cpp:52-118`); 0.3.29K uses the shared
   `DEFINE_ICON_LOAD_SURFACE` macro (`Gfx_icon.cpp:45`, `Tmainform.h:814-834`) which
   returns the same bitmap dimensions. Old `Sys_magicmap.h:4` documents the `-1` stored
   effect id explicitly; 0.3.29K's header omits that comment (`Sys_magicmap.h:4-40`) but
   the code mapping is unchanged.

5. **Effect/emote audio and minor redraw details changed.** Old `Effects::Animate` and
   `Players::Animate` call `sound_mapper->PlayEffectSound(effect_id)` without a distance
   volume (`0.0.28/Sys_effects.cpp:30`, `0.0.28/Sys_players.cpp:164`); new computes
   distance volume and passes it (`Sys_effects.cpp:31-32`, `Sys_players.cpp:88-89`). Old
   effect queue drain set `redraw_needed = true` when closing the library
   (`0.0.28/Gfx_mapeffects.cpp:59`); new does not (`Gfx_mapeffects.cpp:47-55`). These do
   not affect item/effect pixels.

6. **Zero-based effect naming comment.** `0.0.28/Sys_magicmap.h:4` explicitly states
   "stored as the loaded value - 1 (PacketProcessor::DispatchPacket passes
   attack_spell_graphic - 1)". The 0.3.29K bitmap/table code still behaves as
   `effect_id = raw_graphic - 1` (`Packetproces.cpp:1946`, `Gfx_mapeffects.cpp:60`,
   `Gfx_effect.cpp:72`), despite the same-named enum starting at `None = 0`
   (`Sys_magicmap.h:6-7`).

---

## 6. Worked example: spell effect with raw graphic value `N` on an actor at `(x, y)`

### 6.1 General derivation (verified)

Inputs: raw ESF spell `graphic = N` (`Skillvalues.cpp:165`), actor (player or NPC) at
tile `(x, y)`, map scroll offsets `(scroll_x, scroll_y)`, stationarity unless noted.

1. Effect id: `e = N - 1` (`Packetproces.cpp:1722,1749,1774,1946,2076,2132`).
2. Look up row `e` in the §3.2 table for flags `(B, M, S)`, `F`, `L`; only layers with
   the corresponding flag are loaded (`Gfx_effect.cpp:79-105`).
3. Candidate resource ids in `gfx024`:
   `R0 = 3*e + 101 = 3*N + 98`, `R1 = R0 + 1`, `R2 = R0 + 2`
   (`Gfx_mapeffects.cpp:60`, `Gfx_effect.cpp:72`).
4. Let `W, H` be the loaded bitmap dimensions of the **last enabled layer** in order
   `0,1,2` (solid if `S`, else blend if `M`, else base if `B`) — this is the layer whose
   `sheet_width`/`sheet_height` the client keeps in `EffectResource`
   (`Gfx_effect.cpp:93-96,106-107`). `EffectWrapper` size is
   `size_w = W / F`, `size_h = H` (`Gfx_effect.cpp:108-110`,
   `Gfx_mapeffects.cpp:60-62`).
5. Frame rectangle (`Gfx_effect.cpp:39-62`), evaluated for frame `f`:
   ```
   if W > 80:  src = ( (W/F)*f, 0, (W/F)*(f+1), H )
   else:       src = ( 0, 0, W, H )          // whole sheet for every f
   ```
6. Destination top-left in map-view coordinates (stationary actor):
   ```
   dst_x = 32*x - 32*y + scroll_x + 309 - (W/F)/2
   dst_y = 16*x + 16*y + scroll_y + 120 - H/2
   ```
   (`TMainForm.cpp:1768-1773`, `1890-1895`, `2012-2017`, `2115-2120`, `2209-2214`).
   The offset is fixed for all frames; `GetFrameRect` changes only the source rect.
   For walking actors add the `walk_frame` offsets from §3.4
   (`TMainForm.cpp:1774-1796`); add `shake_offset` to `dst_x` when screen shake is
   active (`TMainForm.cpp:1833`, `1960`, `1971`, `1979`, etc.).
7. Offscreen pixel = map-view destination + `(9, 8)` (`Gfx_game.cpp:132-139`,
   `Gfx_game.cpp:422-423`), clipped to `view_rect = [0,620) x [0,300)`
   (`Gfx_game.cpp:136-139`, `Gfx_game.cpp:410-429`).

### 6.2 Concrete all-three-layer case: `N = 1` (verified mapping; illustrative dimensions)

`N = 1` gives `e = 0`; row 0 has `(B,M,S) = (T,T,T)`, `F = 4`, `L = 2`
(`Sys_magicmap.cpp:10-12`, `Sys_magicmap.cpp:121`, `Sys_magicmap.cpp:174`). Candidate
layers: `R0 = 101` base, `R1 = 102` blend, `R2 = 103` solid (`Gfx_mapeffects.cpp:60`).
The enum symbol for index 0 is `SpellEffect_None`, but `StartEffect(0)` is accepted
(`Sys_players.cpp:2570`) and row 0 is fully enabled; no special offset branch for id 0
exists in `TMainForm.cpp:1797-1824`/`1919-1946`. For this concrete demonstration assume
the last enabled layer (`R2 = 103`) is 200x100 px (`W=200,H=100`, an **illustrative
assumption, not read from game data**). Then `W/F = 50`, `size_h = 100`,
`dst_x = 32*x - 32*y + scroll_x + 309 - 25`, `dst_y = 16*x + 16*y + scroll_y + 120 - 50`.

Using tile `(x,y) = (4,4)`, `scroll_x = scroll_y = 0`, the destination is:

```
dst_x = 32*4 - 32*4 + 0 + 309 - 25 = 284
dst_y = 16*4 + 16*4 + 0 + 120 - 50 = 198
```

Map-view destination `(284, 198)` (offscreen `(293, 206)` after the `(9,8)` view offset).
For each frame `f`, the draw calls on an actor (player or NPC) in order are:

| Frame `f` | Source rect `(left, top, right, bottom)` | Call 1: behind actor, `gfx024` | Call 2: after actor, `gfx024` | Call 3: after actor, `gfx024` |
|---:|---|---|---|---|
| 0 | `(0, 0, 50, 100)` | resource `101`, dest `(284,198)`, `BlitClipped` opaque color-keyed | resource `102`, dest `(284,198)`, `BlitClippedHalfBlend` (50/50) | resource `103`, dest `(284,198)`, `BlitClipped` opaque color-keyed |
| 1 | `(50, 0, 100, 100)` | same as above, src `(50,0,100,100)` | same, src `(50,0,100,100)` | same, src `(50,0,100,100)` |
| 2 | `(100, 0, 150, 100)` | same, src `(100,0,150,100)` | same, src `(100,0,150,100)` | same, src `(100,0,150,100)` |
| 3 | `(150, 0, 200, 100)` | same, src `(150,0,200,100)` | same, src `(150,0,200,100)` | same, src `(150,0,200,100)` |

Exact source rect formula is `(50*f, 0, 50*(f+1), 100)` because `W=200 > 80`; the same
`W,H` is used for all three layers by the client's shared `sheet_width/sheet_height`
fields (`Gfx_effect.cpp:39-59,93-96`). If `W <= 80`, every frame would use
`(0,0,W,H)` (`Gfx_effect.cpp:53-59`) even though destination centering still uses
`W/F` (`Gfx_effect.cpp:108-109`). The actor is drawn between call 1 and call 2:
`DrawPlayer` (`TMainForm.cpp:1846-1849`) or `DrawNpc` (`TMainForm.cpp:2077-2105`).
Call 2 uses `BlitClippedHalfBlend` (`TMainForm.cpp:1971-1973`), call 3 uses
`BlitClipped` (`TMainForm.cpp:1979-1981`); for an NPC the same calls occur at
`TMainForm.cpp:2071-2073` (layer0), `TMainForm.cpp:2173-2175` (layer1), `TMainForm.cpp:2182-2184`
(layer2).

**Frame schedule for `N=1` on an actor (`F=4,L=2`)**: as traced in §3.3, the first
`Animate` after `StartEffect` renders frame `1`, then `2`, `3`, `0`, `1`, `2`, `3`, and
the next `Animate` stops the effect (no frame drawn). That is 7 visible animation ticks
(nominal 7 * 120 ms = 840 ms **[inferred]** from the timer constants). Map-tile use of
the same effect would draw frame `0` before the first `Animate` and complete after 8
`Animate` calls, but only `layer1` and `layer2` are drawn for map effects (base layer0
is never drawn there, §3.2).

### 6.3 Two-layer heal-style case: `N = 10` (verified mapping; illustrative dimensions)

`N = 10` gives `e = 9` (`SpellEffect_Heal`); row 9 has `(B,M,S) = (F,T,T)`, `F = 5`,
`L = 1` (`Sys_magicmap.cpp:37-39`, `Sys_magicmap.cpp:132-133`,
`Sys_magicmap.cpp:189-190`). Candidate ids: `R0 = 128` base (disabled, **not requested or
loaded**), `R1 = 129` blend, `R2 = 130` solid. The last enabled layer is `layer2` (`130`).

For illustrative `W=250, H=100` (from resource `130`) and tile `(4,4)`, scroll `(0,0)`:
`size_w = 250/5 = 50`, `size_h = 100`,
`dst = (32*4 - 32*4 + 309 - 25, 16*4 + 16*4 + 120 - 50) = (284, 198)`. Since
`W=250 > 80`, frame `f` source rect is `(50*f, 0, 50*(f+1), 100)` for `f=0..4`. For each
frame the draw calls after the actor are:

| Frame `f` | `gfx024` resource `129` (blend layer 1) | `gfx024` resource `130` (solid layer 2) |
|---:|---|---|
| 0 | src `(0,0,50,100)`, dest `(284,198)`, `BlitClippedHalfBlend` | src `(0,0,50,100)`, dest `(284,198)`, `BlitClipped` opaque color-keyed |
| 1 | src `(50,0,100,100)`, same dest, half-blend | same src, same dest, opaque color-keyed |
| 2 | src `(100,0,150,100)`, same dest, half-blend | same src, same dest, opaque color-keyed |
| 3 | src `(150,0,200,100)`, same dest, half-blend | same src, same dest, opaque color-keyed |
| 4 | src `(200,0,250,100)`, same dest, half-blend | same src, same dest, opaque color-keyed |

There is no base-layer draw call because `base_layer[9] = false` (`Sys_magicmap.cpp:37`)
and `Gfx_effect.cpp:79-81` skips loading resource `128`; the player behind block is not
entered because `player.effect_base_layer` is false (`TMainForm.cpp:1760`). For `L=1`
the actor schedule renders frames `1,2,3,4` on ticks A-D (frame `0` is not drawn for a
single loop), then stops on tick E: 4 visible ticks, nominal 480 ms **[inferred]** from
the timer constants. For map-effect use, frame `0` would be drawable before the first
animate but only resources `129` and `130` are drawn (no layer0, §3.2).

---

## 7. Open questions

1. **`effect_id = 0` / `SpellEffect_None` naming.** `MagicMapper` row 0 enables all three
   layers and `StartEffect(0)` is accepted (`Sys_magicmap.cpp:10-12`,
   `Sys_players.cpp:2570`), while the enum symbol is `SpellEffect_None = 0`
   (`Sys_magicmap.h:6`). Is `effect_id 0` (raw ESF `graphic = 1`) actually used by game
   data, and should a reimplementation play it or treat 0 as "no effect"? Source evidence
   only establishes the code path, not the data intent.
2. **Uninitialized mapper entries 34..239.** Only indices `0..=33` are assigned
   (`Sys_magicmap.cpp:8-112`); the object is created with `new MagicMapper()`
   (`TMainForm.cpp:414`). The original's behaviour for effect ids `34..239` depends on
   indeterminate memory; the intended policy (treat as unsupported vs fallback layers) is
   not specified.
3. **`Npcs::StartEffect` bounds.** Unlike players/map effects, it does not reject negative
   or `>=240` ids (`Sys_npcs.cpp:772-791`). Reimplementation should decide whether to
   mirror the guard or match the undefined original for `graphic = 0` on NPCs.
4. **Emote face indices for ids 12, 13, 15.** `emote_strip` contains 11 13x14 cells
   (`Sys_players.cpp:1566-1572`, `Gfx_player.cpp:226-235`, 143px wide) but `DrawPlayer`
   indexes `GetEmoteFaceRect(emote_id - 1)` for emote ids up to 13/15 (`Sys_players.cpp:2654-2662`,
   `Sys_players.cpp:337-348`, `Sys_players.cpp:265-270`), yielding `left >= 143` outside
   the strip. Whether the original DirectDraw blit silently clipped/failed or the asset
   layout differs from the 0.0.28 data is not resolved by source alone; likewise whether
   level-up should show the face overlay.
5. **Zero-based graphic 0 on inventory/paperdoll.** Inventory `DrawInventoryGrid` passes
   `GetGraphic - 1` without a `>= 0` guard (`Gfx_interface.cpp:2474-2475`) and the
   wrapper stores `unsigned short graphic_id` (`Gfx_useritem.h:10`); paperdoll checks
   `> 0` and skips raw graphic 1 (`Gfx_game.cpp:2118-2177`). Intended handling of item
   graphic 0/1 in previews should be agreed across all item surfaces.
6. **Hotkey bar size/type confusion.** `DrawHotkeys` loads
   `item_type = item_values->GetSize(id)` into an `unsigned char` and compares it with
   `EifItemType_*` values (2,3,6,1,5) (`Gfx_game.cpp:2238-2283`), even though `GetSize`
   returns the 0-based `ItemSize` enum (`Itemvalues.cpp:360-366`). Whether this is a bug
   or intentional mapping of small size values to icon-slot layout is unclear.
7. **Narrow effect sheets.** `GetFrameRect` uses the whole sheet when `sheet_width <= 80`
   (`Gfx_effect.cpp:45-59`), while `LoadSurfaces` still returns `width/frame_count`
   (`Gfx_effect.cpp:108-110`) for centering. Whether any shipped `gfx024` sheet is
   `<= 80` px wide (and would therefore be off-center and static) is data-dependent and
   not confirmed by source.
8. **Layer bitmap dimensions.** The client uses the last enabled layer's sheet
   width/height for every layer's `GetFrameRect` (`Gfx_effect.cpp:93-96,39-59`). It is
   not confirmed from source/data whether all enabled layers of an effect always share
   identical dimensions; if they do not, the exact crop/out-of-bounds behaviour is
   implementation-defined in DirectDraw.
