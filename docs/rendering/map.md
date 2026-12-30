# Map rendering specification — Endless Online 0.3.29K

This document specifies what the Endless Online **0.3.29K** client draws for an EMF map and how it
positions, orders, blends and animates the pieces. It is written as a reimplementation reference.

## Citation key and confidence

- `file.cpp`/`file.h` without a prefix means
  [`eo-verity/client/game-0.3.29k/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k) (the 0.3.29K source of truth).
- `game/file.cpp` means [`eo-verity/client/game/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game) (the 0.0.28 comparison source).
- `crates/eostudio-core/src/map.rs`, `crates/eostudio-core/src/gfx_ids.rs` and `docs/egf.md` are EO
  Studio files in this repository.
- **Verified** = directly visible in the cited code. **Derived** = arithmetic rearrangement or
  consequence of cited code. **Inferred** = stated as an inference. Anything not verified is listed
  under "Open questions".

The 0.3.29K map viewport is drawn by `TMainForm::RenderGame_ViewPort_Frame`
(`TMainForm.cpp:1500-3013`). The older 0.0.28 client has the same drawing code inline in
`TMainForm::Timer1Timer` (`game/TMainForm.cpp:1030-1805`).

---

## 1. Data model and layer names

### 1.1 EO Studio model versus client array names

EO Studio's nine layer names, in EMF file order, are `ground`, `objects`, `overlay`, `down_wall`,
`right_wall`, `roof`, `top`, `shadow`, `overlay2`
(`crates/eostudio-core/src/map.rs:16-31`). The client reads the nine layer sections in exactly that
order into `ground_tiles`, `objects`, `masks`, `walls`, `walls_next_row`, `top_tiles`,
`overlay_tiles`, `blend_tiles`, `top_masks` (`Mapprotection.cpp:308-434`; `Mapprotection.h:54-63`;
`ClearMap` clears the same nine arrays `Mapprotection.cpp:1295-1315`).

**Verified mapping** (client internal names differ from the protocol/EO Studio names):

| EMF layer index | EO Studio / protocol name (`crates/eostudio-core/src/map.rs:21-31`) | Client array (`Mapprotection.h:54-63`) | Graphic library (`Fileprotection.h:21-53`) | Resource id from stored value `g` | Draw anchor (view pixels) | Animation |
|---:|---|---|---|---|---|---|
| 0 | `ground` | `ground_tiles` | `GfxLibrary_MapTiles` = 3 → `gfx003` | `g + 100` (`Gfx_maptiles.cpp:66`) | `(x, y)` of tile top-left (`TMainForm.cpp:1562-1563,1573-1574`) | 4-frame if width ≥250 (`Gfx_tile.cpp:69-70`) |
| 1 | `objects` | `objects` | `GfxLibrary_MapObjects` = 4 → `gfx004` | `g + 100` (`Gfx_mapobjects.cpp:66`) | `(screen_x + 30 - w/2, screen_y + 30 - h)` (`TMainForm.cpp:1726-1727`) | none |
| 2 | `overlay` | `masks` | `GfxLibrary_MapMasks` = 5 → `gfx005` | `g + 100` (`Gfx_mapmasks.cpp:66`) | `(screen_x + 30 - w/2, screen_y + 30 - h)` (`TMainForm.cpp:2247-2248`) | none |
| 3 | `down_wall` | `walls` | `GfxLibrary_MapWalls` = 6 → `gfx006` | `g + 100` (`Gfx_mapwalls.cpp:66`, `:141`) | `(screen_x, screen_y + 31 - h)` (`TMainForm.cpp:2261,2265-2266`) | 4-frame if width ≥120 (`Gfx_wall.cpp:69-70`) |
| 4 | `right_wall` | `walls_next_row` | `GfxLibrary_MapWalls` = 6 → `gfx006` | `g + 100` (`Gfx_mapwalls.cpp:66`, `:141`) | `(screen_x, screen_y + 31 - h + 16)` for cell `(ii,n)` reading `walls_next_row[ii][n+1]` (`TMainForm.cpp:2275-2288`) | 4-frame if width ≥120 (`Gfx_wall.cpp:69-70`) |
| 5 | `roof` | `top_tiles` | `GfxLibrary_MapTops` = 7 → `gfx007` | `g + 100` (`Gfx_maptops.cpp:66`) | `(screen_x, screen_y - 64)` (`TMainForm.cpp:2303-2304`) | none |
| 6 | `top` | `overlay_tiles` | `GfxLibrary_MapTiles` = 3 → `gfx003` | `g + 100` (`Gfx_maptiles.cpp:66`) | `(screen_x, screen_y - 32)` (`TMainForm.cpp:1699-1707`) | none (drawn with `surface_rect`, not `GetFrameRect`) |
| 7 | `shadow` | `blend_tiles` | `GfxLibrary_Shadows` = 22 → `gfx022` | `g + 100` (`Gfx_mapblends.cpp:66`) | `(cell_x - 24, cell_y - 12)`, alpha 48 (`TMainForm.cpp:1605-1606`) | none |
| 8 | `overlay2` | `top_masks` | `GfxLibrary_MapMasks` = 5 → `gfx005` | `g + 100` (`Gfx_mapmasks.cpp:66`) | `(cell_x + 30 - w/2, cell_y + 30 - h)` (`TMainForm.cpp:2328-2333`) | none |

Notes:

- The generic layer loader macro `DEFINE_LOAD_SURFACE` loads resource `resource_id` from the EGF
  library, copies it to an offscreen surface, records `surface_rect = (0,0,w,h)`, and sets the
  black colour key (`Tmainform.h:274-298`).
- `Gfx_bank.cpp` is the **bank window** background loader, not a map bank/vault loader
  (`Gfx_bank.cpp:9-33`; `Gfx_bank.h:19-25`); its only map relevance is `GraphicSize`
  (`Gfx_bank.h:9-13`).
- The library numbers are the same in 0.0.28 (`game/Gfxprotection.h:100-128`) and 0.3.29K
  (`Fileprotection.h:21-53`).
- `tiles->RequestGraphic` / `objects->RequestGraphic` / etc. are asynchronous caches: if a graphic
  is not loaded the call queues it, returns false, and the draw is skipped; `redraw_needed = true`
  schedules a later frame (`Gfx_maptiles.cpp:120-137`, `Gfx_mapobjects.cpp:120-137`,
  `TMainForm.cpp:1568-1580`). A renderer with plain decoded bitmaps can draw immediately from the
  resource id.

### 1.2 Special values and the fill/background tile

- Stored graphic value `0` means empty. Every layer draw is gated by `value >= 1` and a resource id
  is only computed for non-zero values (`TMainForm.cpp:1566,1597,1699,1709,2239,2253,2275,2296,2320`).
- The header `fill_tile` is read from bytes 40–41 (1-based inclusive positions in the file)
  (`Mapprotection.cpp:171`) and is copied into **every** cell of the 250×250 `ground_tiles` array
  before the explicit ground rows are read (`Mapprotection.cpp:183-188`). Explicit ground-layer
  entries overwrite the fill value, **including an explicit stored value 0**, which therefore makes
  a hole showing the view clear colour (`Mapprotection.cpp:308-322`; draw gate
  `TMainForm.cpp:1566`). This matches EO Studio preserving explicit ground zeros in `zeros`
  (`crates/eostudio-core/src/map.rs:455-460`).
- If `fill_tile == 0`, no ground tile is drawn anywhere it is not explicitly overridden; the view
  clear colour is the viewport background (`TMainForm.cpp:1543`; fill colour
  `MakeColor(8,8,8)` at `Gfx_game.cpp:82`).
- The header width/height are stored decoded numbers (`Mapprotection.cpp:168-169`). The client
  treats them as the **inclusive maximum tile coordinate**: ground loops run `j <= last_x` with
  `last_x = map->GetWidth()`, and `i <= last_y` with `last_y = map->GetHeight()`
  (`TMainForm.cpp:1545-1554,1556-1559`). EO Studio stores the raw header values
  (`crates/eostudio-core/src/map.rs:44-45`); `crates/eostudio-formats/src/emf.rs:110-113` notes the server adds one. The client's
  inclusive loop is equivalent to an effective grid of `0..=width` × `0..=height`.

---

## 2. Screen projection and viewport

### 2.1 Viewport and clipping

- The game view is a 620×300 sub-rectangle at `view_rect = (0,0)-(620,300)`
  (`Gfx_game.cpp:136-139`), placed on the offscreen surface at `view_clip_rect =
  (9,8)-(629,308)` (`Gfx_game.cpp:132-135`).
- `BlitClipped(x, y, source, src_rect)` draws to offscreen `(clipped_x + 9, clipped_y + 8)` with
  `DDBLTFAST_SRCCOLORKEY | DDBLTFAST_WAIT`, after clipping both destination and source to the view
  (`Gfx_game.cpp:410-429`; `ClipSourceRect` handles the source crop). All normal map layers use
  `BlitClipped`; the alpha and half-blend variants use the same view clipping and add `(9,8)`
  (`Gfx_game.cpp:334-361,364-391`). A draw whose rectangle is completely outside
  `view_rect`/`view_clip_rect` is skipped (`Gfx_game.cpp:394-407`).
- No offscreen resolution is assumed here beyond the above clip rectangles.

### 2.2 Tile-to-screen formula

Let `(cx, cy)` be the view-centre tile (`map->GetCenterX()/GetCenterY()`), and let `sx`, `sy` be
`map->GetScrollOffsetX()/GetScrollOffsetY()`. The map controller computes:

```
scroll_offset_x = -32 * cx + 32 * cy
scroll_offset_y = -16 * cx - 16 * cy
```

when not scrolling (`Mapprotection.cpp:1206-1207`); during a scroll step it uses the same formulas
with a step offset (`Mapprotection.cpp:1156-1185`). The renderer treats `GetScrollOffsetX/Y` as
`VerityDrawnScroll` wrappers around those values (`Mapprotection.cpp:1285-1293`).

For tile `(x, y)` the client computes the tile's top-left in view pixels:

```
screen_x = sx + 32*x - 32*y + 278
screen_y = sy + 16*x + 16*y + 134
```

Ground/tile loop: `TMainForm.cpp:1562-1563`; row loop: `TMainForm.cpp:1620-1622`; shadows:
`TMainForm.cpp:1593-1594`; top masks: `TMainForm.cpp:2316-2317`. A screen shake adds
`shake_offset` to `screen_x` only (never `screen_y`) in all map passes
(`TMainForm.cpp:1541-1542,1564-1565,1595-1596,1623-1624,2318-2319`).

Substituting idle scroll offsets gives the centre-relative form (**Derived**):

```
screen_x = 32*(x - cx) - 32*(y - cy) + 278
screen_y = 16*(x - cx) + 16*(y - cy) + 134
```

Thus the centre tile `(cx, cy)` has top-left `(278, 134)`; the 64×32 diamond occupies
`(278,134)-(342,166)` and its centre is view centre `(310, 150)`. A tile's 64×32 rectangle is its
projection footprint; ground tiles draw that rectangle at `(screen_x, screen_y)`
(`TMainForm.cpp:1573-1574`).

The same anchor form appears with different constants elsewhere: sign hit test and click anchors
use `+310/+102` (`Mapprotection.cpp:704-705`); NPC effect and MapEffect anchors use `+309/+120`
(`TMainForm.cpp:2013-2015,2210-2212`); player base anchor uses `+310/+102`
(`Gfx_global_sprites.cpp:464-465`).

### 2.3 Tiles visited for a given screen

The renderer first sets the visited rectangle from the view centre, not from a screen-space
intersection:

```
first_x = max(0, cx - 28)
last_x  = min(map.width, cx + 28)
first_y = max(0, cy - 28)
last_y  = map.height
```

(`TMainForm.cpp:1544-1554`). Notice `last_y` is **not** `cy + 28`; the rows extend to the bottom of
the map (`TMainForm.cpp:1545-1554`). Ground and shadow passes iterate
`y = first_y..last_y`, `x = first_x..last_x`, inclusive, with `x` as the inner loop
(`TMainForm.cpp:1556-1583,1587-1612`). The main row pass and top-mask pass start one row earlier:
`n = first_y - 1..last_y` / `jj = first_y - 1..last_y`, with `x` inner
(`TMainForm.cpp:1613-1616,2310-2313`). This extra row is for `walls_next_row[ii][n+1]`, which is
read with `n+1` (`TMainForm.cpp:2275-2276`).

Actual per-layer draw culling uses asymmetric ranges around `(cx, cy)` (`Packetcontrols.cpp:327-400`).
Let `dx = |to_x - from_x|`, `dy = |to_y - from_y|` and the `from` tile be the view centre:

| Predicate | Code condition | Used by |
|---|---|---|
| `IsInDrawRange` | `dx + dy <= 14` always | ground, ground items, `overlay_tiles` (layers 0,6), `top_tiles` (layer 5) (`TMainForm.cpp:1566,1675,1700,2297`) |
| `IsWallInDrawRange` | if `from_x < to_x && from_y < to_y`: `dx + dy <= 40 && dx <= from_x + 19 && dy <= from_y + 19`; else `dx + dy <= 13` | `walls`, `walls_next_row` (`TMainForm.cpp:2254,2276`) |
| `IsObjectInDrawRange` | if `from_x < to_x && from_y < to_y`: `dx + dy <= 24`; else `dx + dy <= 15` | shadows, `masks` (layer 2), `top_masks` (layer 8) (`TMainForm.cpp:1599,2240,2321`) |
| `IsTallObjectInDrawRange` | if `from_x < to_x && from_y < to_y`: `dx + dy <= 32`; else `dx + dy <= 15` | `objects` (layer 1) (`TMainForm.cpp:1710`) |

These predicates are **verified** in `Packetcontrols.cpp:327-400`; note the wall condition compares
`dx`/`dy` against `from_x + 19`/`from_y + 19` (using centre coordinates, not a constant bound)
(`Packetcontrols.cpp:337-340`). Players, NPCs and map effects have no draw-range predicate in the
viewport loop; they are walked whenever the row loop visits their tile (subject to the row bounds
and their own list culling elsewhere) (`TMainForm.cpp:1738-2238`).

---

## 3. EMF graphic layers: anchors and drawing details

All layer bitmaps are drawn with the black colour key (except the explicit alpha/half-blend cases
in §4). The per-tile pixel anchors in view coordinates are:

### 3.1 Ground (layer 0, `ground` / `ground_tiles`, `gfx003`)

- Resource id `g + 100` (`Gfx_maptiles.cpp:66`).
- Draw at `(screen_x, screen_y)` using frame rect `TileResource::GetFrameRect(map->tile_frame)`
  (`TMainForm.cpp:1568-1577`).
- Frame logic is in §6. If `ground_tiles[y][x]` is 0, nothing is drawn
  (`TMainForm.cpp:1566`).
- The fill tile is preloaded into all 250×250 cells as described in §1.2
  (`Mapprotection.cpp:183-188`).

### 3.2 Objects (layer 1, `objects` / `objects`, `gfx004`)

- Resource id `g + 100` (`Gfx_mapobjects.cpp:66`).
- Width/height cached when loaded (`Gfx_mapobjects.cpp:66-68`); draw at
  `object_x = screen_x + 30 - width / 2`,
  `object_y = screen_y + 30 - height` (`TMainForm.cpp:1726-1727`).
- Gated by `IsTallObjectInDrawRange` (`TMainForm.cpp:1709-1710`).
- Object is hidden if the tile's internal `TileSpec` is `TileSpec_Trap` and
  `trap_reveal_timer < 1`, or `TileSpec_HiddenSpikes` and `players->FindPlayerAt(ii,n) < 0`
  (`TMainForm.cpp:1712-1717`; `FindPlayerAt` returns `-1` when no player is on the tile,
  `Sys_players.cpp:2457-2470`). Internal `TileSpec_Trap` = 33 corresponds to stored spec 34
  (`Mapobject.h:57`; stored spec → internal spec is `spec - 1` at `Mapprotection.cpp:268-269`).

### 3.3 Overlay (layer 2, `overlay` / `masks`, `gfx005`)

- Resource id `g + 100` (`Gfx_mapmasks.cpp:66`).
- Same anchor as objects: `(screen_x + 30 - width / 2, screen_y + 30 - height)`
  (`TMainForm.cpp:2247-2248`), drawn with `BlitClipped` (`TMainForm.cpp:2251`).
- Gated by `IsObjectInDrawRange` (`TMainForm.cpp:2239-2240`).
- Despite the client names `masks` / `Gfx_mapmasks`, this is a **keyed colour bitmap overlay**, not
  an alpha or stencil mask: `MaskResource` is loaded by `DEFINE_LOAD_SURFACE` with a black colour
  key (`Gfx_mask.cpp:10-34`; `Tmainform.h:276-298`).

### 3.4 Down wall (layer 3, `down_wall` / `walls`, `gfx006`)

- Resource id `g + 100` (`Gfx_mapwalls.cpp:66`).
- Draw at `(screen_x, screen_y + 31 - height)` (`TMainForm.cpp:2258-2266`) using
  `GetFrameRect(map->tile_frame)` (`TMainForm.cpp:2265-2266`).
- Gated by `IsWallInDrawRange` on the tile `(ii, n)` (`TMainForm.cpp:2253-2254`).

### 3.5 Right wall (layer 4, `right_wall` / `walls_next_row`, `gfx006`)

- Resource id `g + 100` (`Gfx_mapwalls.cpp:66`).
- The entry is `walls_next_row[ii][n + 1]`, looked up while processing cell `(ii, n)`, only when
  `n < map->GetHeight()` (`TMainForm.cpp:2275-2278`). It is culled with
  `IsWallInDrawRange(center, ii, n + 1)` (`TMainForm.cpp:2276`).
- Draw coordinates (computed in the `(ii, n)` iteration):
  `x = screen_x(ii, n)`, `y = screen_y(ii, n) + 31 - height + 16`
  (`TMainForm.cpp:2283-2288`). Since tile `(ii, n+1)` has `screen_x' = screen_x(ii,n) - 32` and
  `screen_y' = screen_y(ii,n) + 16`, this is **equivalent (Derived)** to
  `(screen_x' + 32, screen_y' + 31 - height)`: the same bottom anchor as the down wall, shifted
  right by one tile half-width.

### 3.6 Roof (layer 5, `roof` / `top_tiles`, `gfx007`)

- Resource id `g + 100` (`Gfx_maptops.cpp:66`).
- Draw at `(screen_x, screen_y - 64)` (`TMainForm.cpp:2303-2304`), full `surface_rect`.
- Gated by `n >= 0` and `IsInDrawRange(center, ii, n)` (`TMainForm.cpp:2296-2298`).

### 3.7 Top (layer 6, `top` / `overlay_tiles`, `gfx003`)

- Resource id `g + 100`, loaded from the **MapTiles** cache `gfx->tiles` (`TMainForm.cpp:1699-1704`;
  `Gfx_maptiles.cpp:66`), not from `gfx007`.
- Draw at `(screen_x, screen_y - 32)` (`TMainForm.cpp:1706-1707`), full `surface_rect`.
- Gated by `n >= 0` and `IsInDrawRange` (`TMainForm.cpp:1699-1701`).
- This is the protocol layer named `top`; the client variable is `overlay_tiles` and the local
  variable is `raised_tile` (`TMainForm.cpp:1703`).

### 3.8 Shadow (layer 7, `shadow` / `blend_tiles`, `gfx022`)

- Resource id `g + 100` (`Gfx_mapblends.cpp:66`).
- Drawn in its own pass after all ground, before the row pass (`TMainForm.cpp:1584-1612`).
- Position `(shadow_x - 24, shadow_y - 12)` where `shadow_x/y` are the tile's normal
  `screen_x/y` (`TMainForm.cpp:1593-1594,1605-1606`), using the full `surface_rect` and
  `BlitClippedAlpha(..., 48)` (`TMainForm.cpp:1605-1606`).
- Only drawn when `config->GetShowShadows()` is true (`TMainForm.cpp:1585`).
- Gated by `IsObjectInDrawRange(center, m, blend_y)` (`TMainForm.cpp:1597-1599`).

### 3.9 Overlay2 (layer 8, `overlay2` / `top_masks`, `gfx005`)

- Resource id `g + 100` (`Gfx_mapmasks.cpp:66`).
- Drawn in a second double loop **after** the entire row pass (`TMainForm.cpp:2308-2336`), at
  `(cell_x + 30 - width / 2, cell_y + 30 - height)` using that tile's own `cell_x/y`
  (`TMainForm.cpp:2316-2317,2328-2333`).
- Gated by `IsObjectInDrawRange(center, kk, jj)` (`TMainForm.cpp:2320-2321`).

### 3.10 Non-layer map graphics (items and effects) — anchors for interleaving

- **Ground items** (`map_items`, from the server item list, not EMF chest records) use
  `item_graphic = item_values->GetGraphic(item_id) - 1` (`TMainForm.cpp:1660`). Gold overrides that
  id to `134`, or `135/136/137/138` at amounts `>1`, `>99`, `>9999`, `>99999`
  (`TMainForm.cpp:1663-1673`). Item resource is `2 * item_graphic + 101` in `gfx023`
  (`Gfx_mapitems.cpp:83`), i.e. for raw EIF graphic `g` the EO Studio formula `2*g + 99`
  (`crates/eostudio-core/src/gfx_ids.rs:38-48`) — **consistent**. Anchor:
  `(screen_x + 32 - width/2, screen_y + 16 - height/2)` (`TMainForm.cpp:1683-1684`).
- **NPCs** are `gfx021` resources `40 * graphic + 61` (`Gfx_mapnpcs.cpp:68,243`), matching EO
  Studio's `npc_standing_frame` (`crates/eostudio-core/src/gfx_ids.rs:61-77`). The 0.3.29K viewport
  anchor is `(309 + 32*x - 32*y + scroll_x, 174 + 16*x + 16*y + scroll_y)`
  (`TMainForm.cpp:2084-2085`); the sprite rect is
  `left = x - frame_width/2`, `right = left + frame_width`, `top = y - frame_height`,
  `bottom = y`, then the per-graphic `frame_offsets[graphic-1]` is applied (`Gfx_global_npcs.cpp:28-49`).
- **Players** anchor at `(310 + 32*x - 32*y + scroll_x, 102 + 16*x + 16*y + scroll_y)`
  (`Gfx_global_sprites.cpp:464-465`); the standing rect is `(x-34, y-18)-(x+34, y+66)` in that
  same `(screen_x, screen_y)` space, shifted +18 in x when
  `direction > FacingDirection_Left` (i.e. Up=2/Right=3 per `Sys_player.h:18-25`), with mirroring
  for `direction >= FacingDirection_Up` (`Gfx_global_sprites.cpp:454-476,1118-1134`).
- **Effects** are `gfx024` resources `3 * effect_id + 101`
  (`Gfx_mapeffects.cpp:60`; layer split `Gfx_effect.cpp:66-110`). The full mapping from raw ESF
  graphic `g` is `3*(g-1)+101 = 3*g+98`, consistent with `crates/eostudio-core/src/gfx_ids.rs:123-135`. MapEffect anchor:
  `(32*x - 32*y + scroll_x + 309 - width/2, 16*x + 16*y + scroll_y + 120 - height/2)`
  (`TMainForm.cpp:2209-2214`); player/NPC effect anchors use the same base plus walking and
  spell-specific offsets (`TMainForm.cpp:1768-1844,1890-1983,2012-2073,2115-2185`).

---

## 4. Draw order

There is **no explicit depth key**. Depth is painter's order: separate ground and shadow passes,
then a row-major `(y, x)` traversal of the map rectangle, and a fixed order of sub-draws within each
visited tile, followed by a top-mask pass and post-map overlays
(`TMainForm.cpp:1543-2389`). The lists of items, players, NPCs and effects are assumed sorted in
the same traversal order and are consumed in step with the tiles (`TMainForm.cpp:1650-1698,
1737-1738,1739-1990,1991-2192,2194-2238`).

### 4.1 Pass structure (pseudocode)

```
RenderGame_ViewPort_Frame():
    shake = is_shaking ? shake_offset : 0
    clear view_clip_rect with view_fill_fx (RGB 8,8,8)
    compute first_x=max(0,cx-28), last_x=min(width,cx+28),
            first_y=max(0,cy-28), last_y=height

    // Pass 1: ground
    for i in first_y..=last_y:
      for j in first_x..=last_x:
        gx = scroll_x + 32*j - 32*i + 278
        gy = scroll_y + 16*j + 16*i + 134
        if shake: gx += shake
        if ground_tiles[j][i] >= 1 and IsInDrawRange(cx,cy,j,i):
          if tile loaded: BlitClipped(gx, gy, tile, GetFrameRect(tile_frame))
          if tile.is_animated: has_animated_tiles = true

    // Pass 2: shadows
    if show_shadows:
      for y in first_y..=last_y:
        for x in first_x..=last_x:
          if blend_tiles[x][y] >= 1 and IsObjectInDrawRange(cx,cy,x,y):
            BlitClippedAlpha(cell_x-24, cell_y-12, shadow, full_rect, alpha=48)

    // Pass 3: main row pass
    for n in first_y-1..=last_y:
      for ii in first_x..=last_x:
        screen_x/y = tile origin for (ii,n); if shake screen_x += shake
        if n >= 0:
          path-marker cursor alpha if (ii,n)==path marker
          grid cursor (see §6/§7) if (ii,n)==cursor
          consume all map_items at (ii,n), draw at (+32-w/2, +16-h/2)
          if overlay_tiles[ii][n] >= 1: draw "top" (layer6) at (screen_x, screen_y-32)
          if objects[ii][n] >= 1 and tall-range and not spec-hidden:
              draw object at (screen_x+30-w/2, screen_y+30-h)
          consume all players at (ii,n):
              if visible: behind effect layer0; player sprite; weapon effect (half-blend);
                         front effect layer1 (half-blend), layer2 (solid)
          consume all npcs at (ii,n):
              if hidden skip sprite; behind effect layer0; NPC sprite with alpha;
              front effect layer1 (half-blend), layer2 (solid)
          consume all map effects at (ii,n):
              layer1 (half-blend) if has_blend_layer, then layer2 (solid) if has_solid_layer
          if masks[ii][n] >= 1: draw overlay (layer2) at (screen_x+30-w/2, screen_y+30-h)
          if walls[ii][n] >= 1 and wall-range:
              draw down wall (layer3) at (screen_x, screen_y+31-h)
        if n < height and walls_next_row[ii][n+1] >= 1 and wall-range(ii,n+1):
              draw right wall (layer4) at (screen_x, screen_y+31-h+16)
        if n >= 0 and top_tiles[ii][n] >= 1 and range:
              draw roof (layer5) at (screen_x, screen_y-64)

    // Pass 4: overlay2
    for jj in first_y-1..=last_y:
      for kk in first_x..=last_x:
        if top_masks[kk][jj] >= 1 and object-range:
          draw overlay2 (layer8) at (cell_x+30-w/2, cell_y+30-h)

    ResetDarkness(255,255)
    AddMapLights(); ApplyDarkness(offscreen); DrawMapEffects(offscreen)   // see §5.5
    if own player was in players list: DrawPlayer(own_player, buffered=true, shake)
    if low_health: TintScreen 4 corner bands 0xAA0000
    if flash: TintScreen 4 corner bands flash_color
    AgeGraphics (when due)
    minimap (mode 1/2) if visible
    DrawNameLabel()  // player emotes/balloons/labels, NPC balloons/labels, hovered item labels
    status icons; popups; boss bars; notification; windows; boxes; corner button
```

Line citations for each phase:

- Clear and bounds: `TMainForm.cpp:1540-1555`.
- Ground pass: `TMainForm.cpp:1556-1583`.
- Shadow pass: `TMainForm.cpp:1584-1612`.
- Main row pass: `TMainForm.cpp:1613-2307`.
  - path marker: `TMainForm.cpp:1627-1635`;
  - grid cursor: `TMainForm.cpp:1636-1649`;
  - ground items: `TMainForm.cpp:1650-1698`;
  - layer 6 `overlay_tiles`: `TMainForm.cpp:1699-1708`;
  - layer 1 `objects`: `TMainForm.cpp:1709-1736`;
  - players: `TMainForm.cpp:1738-1990`;
  - NPCs: `TMainForm.cpp:1991-2193`;
  - map effects: `TMainForm.cpp:2194-2238`;
  - layer 2 `masks`: `TMainForm.cpp:2239-2252`;
  - layer 3 `walls`: `TMainForm.cpp:2253-2273`;
  - layer 4 `walls_next_row`: `TMainForm.cpp:2275-2295`;
  - layer 5 `top_tiles`: `TMainForm.cpp:2296-2305`.
- Top-mask pass: `TMainForm.cpp:2308-2336`.
- Post-map lighting/darkness/effects: `TMainForm.cpp:2343-2345`.
- Own player second draw: `TMainForm.cpp:2346-2352`.
- Low-health/flash tints: `TMainForm.cpp:2353-2370`.
- Aging/minimap/name labels/status icons/UI: `TMainForm.cpp:2371-3011`.

### 4.2 Intra-cell order and "above actors"

Within a tile cell the exact order is:

1. path marker (if on this tile) (`TMainForm.cpp:1627-1635`);
2. grid cursor (if on this tile) (`TMainForm.cpp:1636-1649`);
3. ground items (`TMainForm.cpp:1650-1698`);
4. layer 6 `overlay_tiles` ("top", drawn 32 px higher) (`TMainForm.cpp:1699-1708`);
5. layer 1 `objects` (`TMainForm.cpp:1709-1736`);
6. players, each: behind effect layer0 → player sprite → weapon effect (if attacking, non-ranged,
   half-blend) → front effect layer1 half-blend → front effect layer2 solid
   (`TMainForm.cpp:1760-1984`);
7. NPCs, each: behind effect layer0 → NPC sprite (unless hidden) → front effect layer1 half-blend
   → front effect layer2 solid (`TMainForm.cpp:2001-2188`);
8. map effects: layer1 half-blend then layer2 solid (`TMainForm.cpp:2204-2233`);
9. layer 2 `masks` (`TMainForm.cpp:2239-2252`);
10. layer 3 `walls` (`TMainForm.cpp:2253-2273`);
11. layer 4 `walls_next_row` for `(ii, n+1)` (`TMainForm.cpp:2275-2295`);
12. layer 5 `top_tiles` ("roof", drawn 64 px higher) (`TMainForm.cpp:2296-2305`).

Then, after the entire main loop, layer 8 `top_masks` is drawn over every tile
(`TMainForm.cpp:2308-2336`). After that come darkness/effects, the **own player drawn a second
time** (`TMainForm.cpp:2346-2352`), screen tints, the minimap, all name labels/emotes/balloons,
status icons and UI windows (`TMainForm.cpp:2353-3011`). Thus layers 2 (`overlay`), 3
(`down_wall`), 4 (`right_wall`), 5 (`roof`) and 8 (`overlay2`) are all drawn **above** actors on
the same/overlapping tiles, while layer 6 (`top`) is drawn **below** objects/actors and above
ground.

Notes on list consumption: each loop consumes entries at the front of the list while the
entry's `(x,y)` equals the current tile; if the front entry belongs to a later tile the loop stops
without drawing anything (`TMainForm.cpp:1653-1697,1741-1745,1754,1986-1989,1994-1999,2189-2192,
2197-2202,2234-2237`). This is why the lists must be sorted in traversal order; no per-tile sort
is performed in the renderer.

Player draw branching (walking/attacking/casting/jumping/sitting/standing) and equipment layer
ordering are inside `SpriteGlobalGraphics::DrawPlayer` (`Gfx_global_sprites.cpp:449-1228`); the
map viewport only selects the player's anchor, visibility and buffered/translucent flag
(`TMainForm.cpp:1746-1849`). NPC frame selection (stand frame 0/1 by `idle_frame > 1`, walk frames
`walk_frame+2`, attack frames 6/7, alt attack frame 8, mirrored for directions >Left) is in
`Gfx_global_npcs.cpp:50-185`; `idle_frame` cycles `0,1,2,3,255` on idle-animated graphics
(`Sys_npcs.cpp:345-353`).

### 4.3 Own-player second draw and translucent buffer

At the end of the map pass the client draws the own player again with
`DrawPlayer(&own_player, true, shake_offset)` (`TMainForm.cpp:2346-2352`). The `true` argument sets
`use_frame_buffer = true` (`Gfx_global_sprites.cpp:454-457`), so `BlitFrame` renders the sprite
into a 68×84 `translucent_buffer` instead of straight to the screen
(`Gfx_global_sprites.cpp:1259-1273`, buffer size at `Gfx_global_sprites.cpp:1304-1339`) and then
blits it with `BlitClippedAlpha(..., 100)` (`Gfx_global_sprites.cpp:1338`). The same buffered path
is used for dying/hiding/unhiding/hidden players (`TMainForm.cpp:1846-1849`). This second own-player
pass is therefore an alpha-100 overlay of the same sprite.

---

## 5. Blending, colour key and lighting

### 5.1 Colour key (black transparent) and exceptions

- Every map layer resource surface (`TileResource`, `WallResource`, `ObjectResource`,
  `TopResource`, `MaskResource`, `BlendResource`, `ItemResource`, `EffectResource`, and NPC sheets)
  has `ColorSpaceHighValue = 0` and `ColorSpaceLowValue = 0`, i.e. black RGB `(0,0,0)`, and calls
  `SetColorKey(DDCKEY_SRCBLT, color_key)` after loading
  (`Gfx_tile.cpp:15-18,75-78`; `Gfx_wall.cpp:15-18,75-78`;
  `Tmainform.h:276-298`; `Gfx_effect.cpp:17-19,97-101`; `Gfx_npc.cpp:18-20,78-83`).
- Normal blits use `DDBLTFAST_SRCCOLORKEY` (`Gfx_game.cpp:422-423`), so exactly key colour `0`
  (black) is skipped; all other pixels are copied opaque. NPC frame copying additionally sets
  `SetTransparentColor(clBlack)` while drawing each frame (`Gfx_npc.cpp:103-112`).
- Exceptions:
  - South/north/east/west wall, ground, object, mask, roof, top, item and effect layer pixels are
    all black-keyed.
  - Shadow/alpha layers do not use a hardware colour-key blit; they test the source pixel manually:
    a source pixel is skipped if `(source_pixel & 0xFFFFFF) == 0` (black) in the 32/24-bit paths
    (`Gfx_alpha.cpp:2903-2918` alpha; `Gfx_alpha.cpp:3173-3179` half-blend).
  - `MakeColor(8,8,8)` view background clear is an opaque colour fill (`Gfx_game.cpp:82`;
    `TMainForm.cpp:1543`).
  - Dying/fading NPCs use alpha instead of a pure key (`TMainForm.cpp:2081-2101`).

### 5.2 Shadows (alpha 48)

- Layer 7 (`blend_tiles`, `gfx022`) is the shadow layer, drawn **after ground and before all other
  layers** (`TMainForm.cpp:1584-1612`).
- Its draw call is `BlitClippedAlpha(shadow_x - 24, shadow_y - 12, surface, surface_rect, 48)`
  (`TMainForm.cpp:1605-1606`).
- `BlitClippedAlpha` clips to the view and calls `AlphaBlt` (`Gfx_game.cpp:334-361`). `AlphaBlt`
  clamps `alpha` to `0..255` (`Gfx_alpha.cpp:2648-2652`) and implements per-pixel blending in each
  supported display pixel format (`Gfx_alpha.cpp:2640-2940`). For a 32-bit surface, for source
  pixel `S` and destination pixel `D`:

```
if (S & 0x00FFFFFF) == 0: leave D unchanged
else:
  for each channel position mask M in {0xFF0000, 0x00FF00, 0x0000FF}:
    D_M' = ((((S_M - D_M) * alpha) >> 8) + D_M) & M
```

  (`Gfx_alpha.cpp:2892-2918`). Equivalently, per 8-bit channel the result is
  `out_c = dst_c + floor((src_c - dst_c) * alpha / 256)` (the code's 32-bit unsigned bit-mask
  expression produces the same masked channel bytes); alpha is the final integer 0–255 (48 for
  shadows) (`Gfx_alpha.cpp:2903-2918`; alpha clamp `Gfx_alpha.cpp:2648-2652`). The 555/565/24-bit
  paths use the same formula with that format's masks (`Gfx_alpha.cpp:2660-2891`).

### 5.3 Half-blend

`BlitClippedHalfBlend` calls `HalfBlendBlt` (`Gfx_game.cpp:364-391`). For a 32-bit surface:

```
if (S & 0x00FFFFFF) == 0: leave D unchanged
else:
  D' = ((D & 0xFEFEFE) >> 1) + ((S & 0xFEFEFE) >> 1)
```

(`Gfx_alpha.cpp:3162-3185`). Per 8-bit channel this is `(dst_c >> 1) + (src_c >> 1)` (each half
truncated, no rounding). Other formats use equivalent masked averages (`Gfx_alpha.cpp:2942-3161`).

Used by the map view for:

- player weapon effects (`TMainForm.cpp:1872-1878`);
- player/NPC/MapEffect effect **layer 1** (`TMainForm.cpp:1956-1974,2168-2175,2215-2222`);
- player-menu shadow and health-bar shadows (`TMainForm.cpp:2451-2452`;
  `Gfx_global_npcs.cpp:216-219`; `Gfx_global_sprites.cpp:1534-1539`).

### 5.4 Effect layers and alpha values

- Each effect has up to three consecutive resources in `gfx024`: base/layer0, blend/layer1,
  solid/layer2, starting at `3*effect_id + 101` (`Gfx_mapeffects.cpp:60`;
  `Gfx_effect.cpp:66-110`). Which layers exist is controlled by the magic mapper's
  `base_layer`/`blend_layer`/`solid_layer` flags (`Gfx_effect.cpp:79-81`;
  `Sys_effect.cpp:21-23`).
- Layer 0 is drawn solid with `BlitClipped` (behind the actor: player `TMainForm.cpp:1760-1844`,
  NPC `TMainForm.cpp:2001-2074`); layer 1 is drawn with `BlitClippedHalfBlend`
  (`TMainForm.cpp:1967-1974,2168-2175,2215-2222`); layer 2 is drawn solid with `BlitClipped`
  (`TMainForm.cpp:1975-1982,2177-2185,2224-2232`).
- MapEffect rendering checks only `has_blend_layer` and `has_solid_layer`; its base layer is not
  drawn in this loop (`TMainForm.cpp:2204-2233`; struct has all three flags
  `Sys_effect.h:5-18`).
- NPC fade/death: `npc_alpha` starts `-1`; dying NPCs between countdown 2 and 9 use
  `25 * death_countdown`, otherwise `'\n'` (=10) (`TMainForm.cpp:2086-2093`); wraith/cursed
  mask/ancient wraith use `random(40)+24`, or `'Z'` (=90) when attacking
  (`TMainForm.cpp:2094-2100`). `BlitNpcFrame` uses `BlitClipped` when `alpha >= 255`, otherwise
  `BlitClippedAlpha` (`Gfx_global_npcs.cpp:203-212`).
- Translucent player buffer uses alpha `100` (`Gfx_global_sprites.cpp:1338`).
- Path marker cursor uses `alpha = 24 * path_marker_timer + 12` (`TMainForm.cpp:1630-1634`);
  `AlphaBlt` clamps values over 255 (`Gfx_alpha.cpp:2648-2652`).

### 5.5 Darkness, lights, map glows and screen tints

- Every viewport frame calls `blitter->ResetDarkness(255, 255)` **before** the ground loop
  (`TMainForm.cpp:1555`). `ResetDarkness` stores `darkness = amount` (=255) and only fills the
  darkness map when `darkness != 255` (`Gfx_alpha.cpp:1664-1683`). Therefore darkness is 255 in
  this build.
- `AddMapLights` requires `GetLighting() > 1 && darkness != 255` (`Gfx_alpha.cpp:1811-1816`),
  `AddLight` requires `GetLighting()` and `darkness != 255` (`Gfx_alpha.cpp:1688-1702`), and
  `ApplyDarkness`/`DrawMapEffects` immediately return `-3` when `darkness == 255`
  (`Gfx_alpha.cpp:1745-1753,1860-1864`). Consequently the 0.3.29K map view is **unlit/full-bright**
  despite these calls (`TMainForm.cpp:2343-2345`).
- For completeness, if darkness were enabled, `ApplyDarkness` would multiply each channel by
  `shade / 256` for pixels in the 620×300 view at `(9,8)` (`Gfx_alpha.cpp:1752-1796`), and
  `AddMapLights`/`DrawMapEffects` would iterate `map->glows` (`Gfx_alpha.cpp:1819-1855,1869-1880`).
  In the 0.3.29K source `MapController::glows` is declared (`Mapprotection.h:79`) and read in
  `Gfx_alpha.cpp:1819,1870`, but no code in the source writes/pushes to it and no map loader
  parses glows (exhaustive grep of the 0.3.29K tree) — **Verified absence of writer; inferred that
  the glow feature is dead in this build**.
- Screen tint (`TintScreen`) is active after the own-player second draw:
  - low health calls `TintScreen(OffscreenSurface, side, low_health_alpha, 0xAA0000)` for
    `side = 1,2,3,4` (`TMainForm.cpp:2353-2361`);
  - flash calls the same four sides with `flash_alpha` and `flash_color`
    (`TMainForm.cpp:2362-2370`).
- `TintScreen` tints four 120×120 corner bands anchored at `(9,8)`, `(509,8)`, `(9,188)`,
  `(509,188)` on the offscreen (`Gfx_alpha.cpp:2533-2560`), `percent` clamped to 100
  (`Gfx_alpha.cpp:2527-2538`), with per-32-bit-pixel formula
  `out_c = dst_c + ((tint_c - dst_c) * distance >> 8)`, `distance = (band - d) * (percent * 2.55 / band)`
  where `d` is the band-local distance for that side (`Gfx_alpha.cpp:2533-2538,2576-2618`). The
  formulas are applied to map pixels already drawn (and text/UI later drawn on top).

### 5.6 Summary of blend applications in the map view

| Visual | Layer/source | Function | Alpha | Order |
|---|---|---|---|---|
| Solid ground/objects/overlays/walls/roofs/items | layers 0,1,2,3,4,5,6,8 + items | `BlitClipped` (black key) | 255 | See §4 |
| Shadows | layer 7 `blend_tiles` `gfx022` | `BlitClippedAlpha` | 48 | After ground, before row pass (`TMainForm.cpp:1585-1612`) |
| Path marker | interface `tile_cursor` | `BlitClippedAlpha` | `24*timer+12` | Cursor tile in row pass (`TMainForm.cpp:1627-1634`) |
| Translucent/dying/hidden player | player sheets | `BlitClippedAlpha` via 68×84 buffer | 100 | In actor cell (`TMainForm.cpp:1846-1849`; `Gfx_global_sprites.cpp:1338`) |
| Dying/faded NPC | NPC sheets `gfx021` | `BlitClippedAlpha` | `25*countdown` / 10 / `random(40)+24` / 90 | In actor cell (`TMainForm.cpp:2087-2101`; `Gfx_global_npcs.cpp:203-212`) |
| Effect layer 1 | `gfx024` layer 1 | `BlitClippedHalfBlend` | 1/2 average | After actor sprite (`TMainForm.cpp:1967-1974,2168-2175,2215-2222`) |
| Player weapon effect | interface `weapon_effects` sheet | `BlitClippedHalfBlend` | 1/2 average | After player sprite (`TMainForm.cpp:1872-1878`) |
| Health-bar/player-menu shadows | interface sheets | `BlitClippedHalfBlend` | 1/2 average | With respective actor/menu (`Gfx_global_npcs.cpp:216-219`; `Gfx_global_sprites.cpp:1534-1539`; `TMainForm.cpp:2451-2452`) |
| Low-health / flash tint | offscreen view | `TintScreen` ×4 bands | `percent` | After own-player second draw (`TMainForm.cpp:2353-2370`) |

---

## 6. Animation

### 6.1 Ground tiles and walls

- Recognition is purely by bitmap width at load time:
  - `TileResource::LoadSurface`: `if (size.x >= 250) is_animated = true` (`Gfx_tile.cpp:55-70`).
  - `WallResource::LoadSurface`: `if (size.x >= 120) is_animated = true` (`Gfx_wall.cpp:55-70`).
- Frame count is fixed at 4, and frame width is integer `sheet_width / 4`:
  - Tile `GetFrameRect(frame)`: if `surface_rect.right > 250`, `fw = surface_rect.right / 4`,
    `left = fw*frame`, `right = fw*frame + fw`, `top = 0`, `bottom = surface_rect.bottom`; else
    whole rect (`Gfx_tile.cpp:33-53`).
  - Wall `GetFrameRect(frame)`: if `sheet_width > 120`, same quarter split using
    `sheet_width`/`sheet_height`; else whole rect (`Gfx_wall.cpp:33-53`).
- **Verified threshold discrepancy**: `is_animated` is set for width `>= 250` (tile) / `>= 120`
  (wall), but `GetFrameRect` splits only for width `> 250` / `> 120`. At exactly 250/120 the
  client marks the tile as animated (and keeps redrawing) but draws the whole sheet as one frame
  (`Gfx_tile.cpp:37,69-70`; `Gfx_wall.cpp:37,69-70`). For width not divisible by 4, `fw` floors and
  the trailing remainder columns are never in any frame.
- All ground tiles and all down/right walls use the **same global** `map->tile_frame`
  (`TMainForm.cpp:1574,2266,2288`). It is not per-tile.
- Objects, masks (`overlay`, `overlay2`), tops/roof, shadows and ground items have no frame rect or
  `is_animated` flag: they load one full surface (`Gfx_object.cpp:32-34`; `Gfx_top.cpp:32-34`;
  `Gfx_mask.cpp:32-34`; `Gfx_blend.cpp:32-34`; `Gfx_item.cpp:32-34`) and are drawn with full
  `surface_rect` (`TMainForm.cpp:1706-1707,1728-1731,2249-2251,2301-2304,2330-2333,1687-1688`).
  Thus only ground tiles and walls are map-layer animated in 0.3.29K.

### 6.2 Timing and clock model

- The fast timer is a periodic multimedia timer at 6 ms:
  `timeSetEvent(6, 0, MMTimerProc, 0, TIME_PERIODIC)` (`TMainForm.cpp:499-502`).
  `MMTimerProc` calls `HandleMMTimerEvent` on every callback (`TMainForm.cpp:1108-1112`).
- `HandleMMTimerEvent` increments `timer_ticks` and calls `map->AdvanceTileFrame()` when
  `timer_ticks % 100 == 0` (`TMainForm.cpp:1334-1337,1440-1445`). Nominal tile-frame period =
  `100 * 6 ms = 600 ms` per frame; four frames = 2.4 s cycle.
- `MapController::AdvanceTileFrame` does `tile_frame++`, wraps `>3` to 0, decrements
  `trap_reveal_timer` if >0 (and requests redraw when it reaches 0), and if
  `has_animated_tiles` resets it and sets `redraw_needed = true`
  (`Mapprotection.cpp:48-65`). `has_animated_tiles` is set while rendering if any drawn ground
  tile or wall has `is_animated` (`TMainForm.cpp:1575-1576,2267-2268,2289-2290`), so an animated
  map triggers a redraw every timeline step even if no input changed.
- Render scheduling: `animation_tick_due` is set at `timer_ticks % 20 == 1`
  (`TMainForm.cpp:1431-1432`), i.e. nominal 20 × 6 ms = 120 ms between render-loop attempts, and
  the viewport is redrawn only when dirty or due (`TMainForm.cpp:1477-1494`). `Timer1Timer` also
  runs `LoadPendingGraphic`/`PurgeUnusedGraphics` and calls `RenderMainLoop`
  (`TMainForm.cpp:1244-1331`).
- 0.0.28 uses the same effective timing with different divisors: timer period 12 ms
  (`game/TMainForm.cpp:318-321`), `AdvanceTileFrame` every 50 ticks = 600 ms
  (`game/TMainForm.cpp:756-761`), `animation_tick_due` every 10 ticks = 120 ms
  (`game/TMainForm.cpp:747-748`). `tile_frame` and the 4-frame wrap are the same
  (`game/Mapprotection.cpp:48-53`).

### 6.3 Effects and NPC idle animation

- Effect sheets are cut by the effect table's frame count: `frame_width = sheet_width / frame_count`
  if `sheet_width > 80`, else the whole sheet (`Gfx_effect.cpp:38-62`); `frame_count` comes from
  `magic_mapper->GetFrameCount(effect_index)` where
  `effect_index = (base_resource_id - 101) / 3` (`Gfx_effect.cpp:70-74`). The frame index is the
  entity's `effect_frame`/`frame` field (`TMainForm.cpp:1843,1973,1981,2073,2175,2184,2222,2231`),
  advanced by effects/players/NPCs animation ticks (not `map->tile_frame`).
- NPC idle animation: if the graphic has `has_idle_animation`, `Npcs::Animate` increments
  `idle_frame` and wraps `>3` to 255; standing draws frame 1 when `idle_frame > 1`, else frame 0
  (`Sys_npcs.cpp:345-353`; `Gfx_global_npcs.cpp:167-184`). `has_idle_animation` also controls
  whether frame 1 is loaded in `gfx021` (`Gfx_mapnpcs.cpp:89-103`). `map->tile_frame` is not used
  for NPCs.

---

## 7. Non-graphic map entities and tile specs

### 7.1 Warps and doors

- **Warps**: a warp row tile sets `minimap_mask[x][y] = 1` if `warp_level == 0`, else `2`, and calls
  `AddWarp` (`Mapprotection.cpp:273-295`). There is no viewport draw call for the warp itself
  (`TMainForm.cpp:1613-2307` has no warp lookup). If the warp record's `warp_door > 0`, the loader
  marks `has_tile_spec`, adds a door (key 0 if `warp_door == 1`, else the door value) and sets
  internal `TileSpec_Door` (`Mapprotection.cpp:296-304`). Minimap mode draws warp/sign markers from
  `minimap_mask` (`Gfx_interface.cpp:2827-2833`, sign markers `Gfx_interface.cpp:2971,3311`, and the minimap pass `TMainForm.cpp:2385-2388`).
- **Doors**: visible only through the wall layers. `OpenDoor(x,y)` (triggered by the server) checks
  `walls[x][y] > 0` first; if so, it increments that stored graphic id by `1` and calls
  `LoadGraphicNow`; otherwise if `walls_next_row[x][y] > 0`, it increments that one and loads it
  (`Mapprotection.cpp:586-609`). It records `closed_graphic`, sets `close_timer = 24`,
  `open = true`, and changes the tile's internal `TileSpec_Door` (7) to `TileSpec_OpenDoor` (9)
  (`Mapprotection.cpp:610-627`; enum `Mapobject.h:47-50`). The open door is therefore simply the
  next graphic id (+1) on the same wall layer/resource (`stored+101` where closed was `stored+100`),
  drawn by the normal wall code. `MapController::Animate` decrements `close_timer` on every 20-tick
  map animation step (nominal 120 ms), and when it reaches 0 restores `closed_graphic` on the same
  layer, changes `TileSpec_OpenDoor` back to `Door`, plays the close sound, and marks redraw
  (`Mapprotection.cpp:1075-1110`; `map->Animate()` is called every `timer_ticks % 20 == 0`,
  `TMainForm.cpp:1348-1356`). A door tile may also be created by stored tile spec 8
  (`MapTileSpec_Door`) with key 0 (`Mapprotection.cpp:252-253`; enum `Mapobject.h:14`).
- In 0.0.28 the same +1 wall-id door mechanism exists (`game/Mapprotection.cpp:571-615,
  1080-1100`).

### 7.2 Signs, chests, NPC spawns

- **Signs**: parsed from the trailing EMF section into `signs`; no viewport graphic is drawn
  (`Mapprotection.cpp:435-450`; viewport has no sign draw). `minimap_mask = 3` is set
  (`Mapprotection.cpp:448`). Clicking is hit-tested by `FindSignTextAt` against
  `screen_x = 32*x - 32*y + scroll_x + 310`, `screen_y = 16*x + 16*y + scroll_y + 102`, rectangle
  `[screen_x-12, screen_x+23] × [screen_y, screen_y+62]` (`Mapprotection.cpp:697-712`); a click
  opens the normal message box using the first byte as title length (`Sys_mouse.cpp:3255-3273`).
- **Chests**: EMF chest/item records populate `chest_keys` (x, y, key) for interaction; no chest
  graphic is drawn from these records (`Mapprotection.cpp:219-229,564-582`). The tile spec with
  stored value 9 (`MapTileSpec_Chest` = 9, protocol name `chest` = 9 in `crates/eostudio-core/src/map.rs:229-230`) creates
  internal `TileSpec_Chest` (8) and clears `objects[x][y] = 0`
  (`Mapprotection.cpp:248-251`; `Mapobject.h:15,48`). There is no dedicated chest draw call in
  the viewport; any visible chest art comes from the graphic layers.
  **Resolved (F2, open question 4): the visible chest art is the ordinary objects layer
  (`gfx004`).** The map loader reads all tile-spec rows *before* the nine graphic layers:
  the spec loop clears `objects[x][y]` at `Mapprotection.cpp:239-269`, and then the layer
  reader loads layer 1 `objects` from the EMF at `Mapprotection.cpp:307-336` (the nine layer
  sections in file order, `Mapprotection.cpp:307-436`). A nonzero object cell at a chest tile
  therefore survives and is drawn by the normal object pass: stored graphic `g` → `gfx004`
  resource `g + 100` (`Gfx_mapobjects.cpp:66`) at
  `(screen_x + 30 - width/2, screen_y + 30 - height)` (`TMainForm.cpp:1709-1736`). For example,
  `aeven_9` tile `(4,1)` has stored spec `chest` and `objects = 21`, drawing `gfx004`
  resource `121`. A chest tile spec with no object-layer graphic has no dedicated client
  sprite; the editor's chest overlay marker covers it. The earlier claim that the loader
  clears object art for stored specs 1..16 and 20..28 only describes the intermediate spec
  parse, not the loaded map: those cells are subsequently overwritten by the layer reader.
- **NPC spawns**: 0.3.29K parses the spawn records only to set `has_boss` when the NPC value has
  `boss > 0` (`Mapprotection.cpp:200-207`; `npc_values` lookup); no spawn marker is drawn.
  Actual NPCs are the server-driven `npcs` list drawn in the row pass. The boss flag controls a
  status icon / boss bars (`TMainForm.cpp:2395-2400`; `Ctrl_bossbar.cpp`).
- **Ground item spawns / chest item spawns**: EMF `items` are chest keys, not map ground items;
  ground items are the server `map_items` list drawn in the row pass as described in §3.10
  (`TMainForm.cpp:1650-1698`).

### 7.3 Tile specs: stored vs internal values and visual effect

Stored spec values in the EMF are one higher than the client's internal `TileSpec` values for
specs 1..36 (`Mapprotection.cpp:247-251,263-269`; `Mapobject.h:40-69`). EO Studio stores the
protocol/stored values (`crates/eostudio-core/src/map.rs:219-258`).

| Stored spec | Protocol name (`crates/eostudio-core/src/map.rs:220-258`) | Client loader effect (`Mapprotection.cpp:240-269`) | Viewport visual effect |
|---:|---|---|---|
| 0 | `wall` | `blocked=true`, `has_tile_spec=false` (`:243-246`) | none; tile is impassable, no special art |
| 1..8 | chairs, door, etc. | `objects[x][y]=0`, `has_tile_spec=true`, `SetTileSpec(spec-1)`; stored 8 adds a door (`:248-253`) | none beyond clearing object layer; door uses wall layer (§7.1) |
| 9 | `chest` | in 1..16 branch: clears objects, internal `TileSpec_Chest=8` (`:248-251`; `Mapobject.h:48`) | no dedicated chest draw; click handled by `FindChestAt` (`Mapprotection.cpp:741-763`) |
| 10..16 | reserved / bank_vault | clears objects, has spec (`:248-254`) | none |
| 17 | `npc_boundary` | not matched by any branch (`:243-269`) except `spec_grid` stored (`:242`) | none |
| 18 | `edge` | `blocked=true`, `has_tile_spec=false` (`:255-259`) | none; grid cursor suppressed (`TMainForm.cpp:1637`); minimap edge/dot |
| 19 | `fake_wall` | empty branch; not blocked (`:260-262`) | none; minimap draws fake-wall marker (`Gfx_interface.cpp:2815-2817`) |
| 20..28 | board1..8, jukebox | `objects=0`, `has_tile_spec=true`, internal spec = stored-1 (`:263-267`) | none; click hit-tests for boards/jukebox (`Mapprotection.cpp:765-813`) |
| 29..36 | jump, water, reserved31, arena, ambient_source, timed_spikes, spikes, hidden_spikes | `SetTileSpec(spec-1)` only (`:268-269`); not blocked/has_tile_spec by this loader branch | object hidden for internal `Trap` (stored 34) while `trap_reveal_timer < 1`, and for internal `HiddenSpikes` (stored 36) when no player is on the tile (`TMainForm.cpp:1712-1717`) |

Additional verified points:

- The client has no "jail" tile spec or jail draw path; grep of the 0.3.29K source finds no `jail`
  and `map.rs` lists only the protocol specs above (`crates/eostudio-core/src/map.rs:219-258`). "jail" is likely an
  application/server convention rather than a rendered spec — **open question**.
- `water` is stored spec 30, internal `TileSpec_Splash = 29` (`Mapobject.h:54`); it is not drawn
  specially in the map viewport (no branch in `RenderGame_ViewPort_Frame`), only marked in the
  minimap (`Gfx_interface.cpp:2818-2820`). The same applies to spikes/trap visual hiding and the
  minimap dots (`Gfx_interface.cpp:2821-2823`).
- `trap_reveal_timer` is set to `2` by spike packets (`Packetproces.cpp:1555-1557,1575-1576`),
  decremented in `AdvanceTileFrame` every 600 ms, and requests redraw when it reaches 0
  (`Mapprotection.cpp:54-59`). With the object layer present, a trap object is therefore hidden
  when `trap_reveal_timer < 1` and drawn while it is 1 or 2 (`TMainForm.cpp:1714-1715`).
- Grid cursor (only when `config->GetShowGridCursor()`, cursor tile, `!blocked`, `spec_grid != 18`,
  no hovered player-menu option): frame 2 (item) if `map_items->HasItemAt`, else frame 1 if
  `has_tile_spec || players->HasVisiblePlayerAt || npcs->HasNpcAt`, else frame 0
  (`TMainForm.cpp:1636-1649`); `GetWideCellRect(frame)` is a 64×32 cell at `x = 64*frame`
  (`Gfx_interface.cpp:639-648`). The bitmap is `InterfaceBitmap_TileCursor = 124`
  (`Gfxprotection.h:41`) from library `GfxLibrary_GameInterface = 2` (`Fileprotection.h:25`,
  `INTERFACE_GFX_FILE 2` `Gfxprotection.h:141`), loaded by `LoadTileCursor` with black colour
  key (`Gfxprotection.cpp:643`; `Gfx_interface.cpp:994-997`), and blitted at the tile origin
  `(screen_x, screen_y)` (`TMainForm.cpp:1641-1648`). Frame 0 is an orange diamond outline,
  frame 1 white, frame 2 pale yellow; frames 3 and 4 are the small path-marker shapes.
  Path marker uses frame 3 when `timer > 4`, else frame 4, with
  alpha `24*timer+12` (`TMainForm.cpp:1627-1635`).
- Minimap mode 1/2 draws edge, spec, warp/sign and actor dots after the map pass
  (`TMainForm.cpp:2385-2388`; `Gfx_interface.cpp:2760-2834,3110-3170`).

---

## 8. 0.0.28 versus 0.3.29K, and the protection/loader files

### 8.1 EGF ids, formulas, offsets and draw order

- **Graphic library numbers are identical**: map tiles 3, map objects 4, masks 5, walls 6, tops 7,
  shadows 22, map items 23, effects 24, icons 25, NPCs 21 (`game/Gfxprotection.h:100-128`;
  `Fileprotection.h:21-53`).
- **Resource id formulas are identical** in both versions:
  tiles/objects/masks/walls/tops/shadows `+100` (`game/Gfx_maptiles.cpp:82`,
  `game/Gfx_mapobjects.cpp:83`, `game/Gfx_mapmasks.cpp:83`, `game/Gfx_mapwalls.cpp:80,152`,
  `game/Gfx_maptops.cpp:82`, `game/Gfx_mapblends.cpp:83`; 0.3.29K lines cited in §1.1);
  items `2*g+101` for the wrapper id and `2*g+102` for the inventory picture
  (`game/Gfx_mapitems.cpp:103,132`; 0.3.29K `Gfx_mapitems.cpp:83,123`); effects
  `3*g+101` (`game/Gfx_mapeffects.cpp:74`; `Gfx_mapeffects.cpp:60`); NPCs `40*g+61`
  (`game/Sys_npcs.cpp:647`; `Gfx_mapnpcs.cpp:68,243`). EO Studio's `gfx_ids.rs` formulas agree
  with both (`crates/eostudio-core/src/gfx_ids.rs:38-77,111-147`).
- **Tile/wall animation thresholds, quarter-sheet frame split and 4-frame wrap are identical**:
  tile `>250` / `>=250` (`game/Gfx_tile.cpp:34-53,78-85`; 0.3.29K `Gfx_tile.cpp:34-53,69-70`),
  wall `>120` / `>=120` (`game/Gfx_wall.cpp:34-53,78-85`; 0.3.29K `Gfx_wall.cpp:34-53,69-70`),
  and effective 600 ms frame / 120 ms render cadence (see §6.2; `game/TMainForm.cpp:320,
  747-761`; `TMainForm.cpp:500,1431-1445`).
- **Map layer load order and the nine arrays are identical** (`game/Mapprotection.cpp:207-466`;
  `Mapprotection.cpp:171-450`), as are the fill-tile prefill and explicit-zero overwrite
  (`game/Mapprotection.cpp:223,341`; `Mapprotection.cpp:184-188,319`).
- **Viewport pass structure, ground/shadow/row/overlay2 passes, anchors and per-tile order are the
  same** (`game/TMainForm.cpp:1030-1805`; `TMainForm.cpp:1531-2364`): ground
  (`game/TMainForm.cpp:1059-1085`), shadows alpha 48 at `-24,-12` (`game/TMainForm.cpp:1086-1108`),
  row pass (`game/TMainForm.cpp:1110-1785`), top masks (`game/TMainForm.cpp:1760-1785`), own player
  second draw (`game/TMainForm.cpp:1788-1794`), item anchor `+32/+16`, object/mask `+30/+30`,
  walls `+31-h`, side wall `+16`, tops `-64`, overlay `-32` (`game/TMainForm.cpp:1178-1179,
  1218-1219,1198,1698-1699,1713-1714,1735-1736,1755`).
- **Differences that matter to map/actor rendering**:
  1. **NPC anchor moved**: 0.0.28 draws NPCs at
     `(32*x - 32*y + scroll_x + 319, 16*x + 16*y + scroll_y + 182)`
     (`game/Gfx_npcs.cpp:65-67`, rect `:83-86`), while 0.3.29K uses `+309/+174`
     (`TMainForm.cpp:2084-2085`; `Gfx_global_npcs.cpp:28-32`) — a 10 px left / 8 px up change.
  2. **NPC graphic 10 frame offset**: 0.0.28 sets only `frame_offsets[10].y = 5`
     (`game/Sys_npcs.cpp:42`), while 0.3.29K first sets `y = 5` then overwrites
     `frame_offsets[10].x = -15, .y = 9` (`Sys_npcs.cpp:36-44`). This is a 0.3.29K-only duplicate
     assignment and needs confirmation against data — see Open questions.
  3. **Lighting/tints**: 0.3.29K calls `ResetDarkness(255,255)` (making it full-bright),
     `AddMapLights/ApplyDarkness/DrawMapEffects`, and low-health/flash `TintScreen`
     (`TMainForm.cpp:1555,2343-2370`). 0.0.28 has none of these calls between the top-mask pass
     and the own-player second draw (`game/TMainForm.cpp:1788-1808`). Thus 0.0.28 has no
     screen tint pass.
  4. **Tile spec state**: 0.3.29K stores `spec_grid[x][y] = spec` and uses
     `!blocked && spec_grid != 18` plus `GetWideCellRect` for the grid cursor
     (`Mapprotection.cpp:242`; `TMainForm.cpp:1636-1648`; `Gfx_interface.cpp:639-648`).
     0.0.28 has no `spec_grid`; it gates the cursor on `!map->minimap_mask[ii][n]` and uses
     `GetTileCursorRect` (`game/TMainForm.cpp:1134-1146`; old `Mapprotection.h` has
     `minimap_mask` but no `spec_grid` — `game/Mapprotection.h:58`).
  5. **Cache/loader refactor**: 0.0.28 opens EGF libraries directly per cache with
     `LoadLibraryA` and has no `GfxVault` (`game/Gfx_maptiles.cpp:14-31` and siblings);
     0.3.29K centralizes library opens in `GfxVault::OpenLibrary` with `LoadLibraryExA(path,0,35)`
     and expiration (`Gfxvault.cpp:42-63,85-97`). 0.0.28 loads NPC frames into each NPC instance
     (`game/Sys_npcs.cpp:621-700`), while 0.3.29K caches NPC graphics by graphic id
     (`Gfx_mapnpcs.cpp:37-158`). These are caching/lifetime changes, not visual geometry changes
     (apart from differences 1–4).
  6. **Warp/minimap spec handling**: 0.0.28 sets `minimap_mask=1/2` for edge/fake wall specs
     (`game/Mapprotection.cpp:282-289`), whereas 0.3.29K uses `spec_grid`/`blocked` and sets
     minimap mask for warp level presence (`Mapprotection.cpp:242,290-293`). Both add warp doors
     and door tile specs the same way (`game/Mapprotection.cpp:319-325`;
     `Mapprotection.cpp:296-304`).

### 8.2 What Gfxprotection, Gfxvault, Mapprotection, Fileprotection and Gfx_bank do

- **`Gfxprotection.cpp` / `Gfxprotection.h`**: despite the name, this is the graphics **controller**
  and library enum/list, not a decryption/tamper-check module. It constructs all graphics caches
  (`sprites`, `npcs`, `npc_cache`, `objects`, `tiles`, `walls`, `masks`, `tops`, `blends`, `items`,
  `effects`, `icons`) and creates/frees window graphics (`Gfxprotection.cpp:42-120,325-368`), and
  builds EGF file names `gfx\gfxNNN.egf` (`Gfxprotection.cpp:670-699`). `Fileprotection.cpp` holds
  the startup file-existence checker (`Fileprotection.cpp:1-130`).
- **`Gfxvault.cpp`**: manages up to 28 graphics-library handles. `OpenLibrary(file_number)` loads
  the EGF through the path from `FileController::GetGfxPath`, using
  `LoadLibraryExA(path.c_str(), 0, 35)` (`Gfxvault.cpp:42-63`). Flag `35` =
  `DONT_RESOLVE_DLL_REFERENCES | LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE`
  (documented in `docs/egf.md:25-31`), so the image is mapped as data and its `DllMain` is not
  executed. It expires unused libraries after idle ticks (`Gfxvault.cpp:85-97`). There is **no
  decryption or pixel transformation** in `GfxVault`; bitmap extraction is done by Windows
  `LoadFromResourceID` through `GfxTransfers::LoadResourceBitmap` (`Gfxtransfers.cpp:25-44`).
- **`Mapprotection.cpp` / `Mapprotection.h`**: this is the **map controller**, not a protection or
  decryption layer. It reads `./maps/NNNN.emf`, verifies the `EMF` magic, decodes EO numbers and
  strings, populates the nine graphic arrays plus specs/warps/doors/signs/chests, animates
  doors/tile frames/scroll offsets, and handles warps (`Mapprotection.cpp:78-490,1026-1211`).
  The only "protection" check is the map checksum/size comparison before accepting a type-2 warp;
  it downloads the map if local checksum/size differ (`Mapprotection.cpp:78-114,1240-1283`). The
  `.emf` numeric fields are EO-encoded (base-253 + 1, `DecodeNumber` `Packetcontrols.cpp:463-492`;
  string fields `DeobfuscateString` `Packetcontrols.cpp:638-685`), which EO Studio's EMF codec
  already implements (`crates/eostudio-formats/src/emf.rs:1-10`).
- **`Gfx_bank.cpp`**: bank-window surface helper only (`Gfx_bank.cpp:9-33`), no map function.
- **Does this affect a plain-file renderer?** **Verified**: the 0.3.29K pipeline does not decrypt
  EGF resources; it maps EGF as a PE resource DLL (`LoadLibraryExA` flags 35
  `Gfxvault.cpp:54`; `docs/egf.md:25-31`) and reads `RT_BITMAP` resources by numeric id
  (`Gfxtransfers.cpp:25-44`). **Inferred**: a Rust renderer only needs to read the EGF PE's
  numeric `RT_BITMAP` DIBs and decode the EMF fields; it does not need to execute DllMain,
  verify the map checksum, or emulate file-protection downloads. The EMF checksum is for network
  map version agreement (`Mapprotection.cpp:1258-1280`), not for rendering. The only EMF
  "obfuscation" that remains required is the EO number/string encoding
  (`Packetcontrols.cpp:463-492,638-685`), already covered by `emf.rs`.

---

## 9. Worked example: one tile with ground, shadow, object, walls and roof

Assume map centre `(cx, cy) = (10, 10)` (so idle scroll `sx=0`, `sy=-320`), and tile
`T = (10, 10)`. Its view top-left is:

```
screen_x = 0 + 32*10 - 32*10 + 278 = 278
screen_y = -320 + 16*10 + 16*10 + 134 = 134
```

(§2.2 formulas, `Mapprotection.cpp:1206-1207`; `TMainForm.cpp:1620-1622`). Let the concrete
bitmap sizes/ids be:

- ground stored `g=1` → `gfx003` resource `101`, bitmap 64×32;
- shadow stored `g=3` → `gfx022` resource `103`, bitmap 64×32;
- object stored `g=2` → `gfx004` resource `102`, bitmap 32×64;
- down wall stored `g=4` → `gfx006` resource `104`, bitmap 64×96;
- right wall stored `g=5` at `walls_next_row[10][11]` → `gfx006` resource `105`, bitmap 64×96;
- roof stored `g=6` at `top_tiles[10][10]` → `gfx007` resource `106`, bitmap 64×64;
- `show_shadows = true`, no actors/items, no shake.

The draw calls, in exact order, are:

1. **Clear** viewport to RGB(8,8,8) (`TMainForm.cpp:1543`; `Gfx_game.cpp:82`).
2. **Pass 1 — ground** (`TMainForm.cpp:1556-1583`):
   `BlitClipped(278, 134, tile_surface_101, frame_rect(tile_frame))`; destination rectangle
   `(278,134)-(342,166)` (view coordinates; offscreen `(287,142)-(351,174)` after the `(9,8)`
   view offset, `Gfx_game.cpp:418-423`).
3. **Pass 2 — shadow** (`TMainForm.cpp:1585-1612`):
   `BlitClippedAlpha(shadow_x - 24, shadow_y - 12, shadow_surface_103, rect(0,0,64,32), 48)` =
   `BlitClippedAlpha(254, 122, ..., 48)`; view rect `(254,122)-(318,154)`. This occurs **before**
   the row pass, hence under the object/walls/roof (`TMainForm.cpp:1605-1606`).
4. **Pass 3 — row cell `(n=10, ii=10)`** (`TMainForm.cpp:1613-2307`):
   - no path marker/cursor/item/player/NPC/effect/mask on this tile;
   - **object** (`TMainForm.cpp:1709-1736`):
     `object_x = 278 + 30 - 32/2 = 292`,
     `object_y = 134 + 30 - 64 = 100`;
     `BlitClipped(292, 100, object_surface_102, rect(0,0,32,64))` → `(292,100)-(324,164)`.
   - **down wall** (`TMainForm.cpp:2253-2273`):
     `wall_y = 134 + 31 - 96 = 69`;
     `BlitClipped(278, 69, wall_surface_104, frame_rect(tile_frame))` →
     `(278,69)-(342,165)`.
   - **right wall** (`TMainForm.cpp:2275-2295`, entry `walls_next_row[10][11]`):
     `side_wall_y + 16 = 134 + 31 - 96 + 16 = 85`;
     `BlitClipped(278, 85, wall_surface_105, frame_rect(tile_frame))` →
     `(278,85)-(342,181)`. (Equivalently relative to tile `(10,11)` at `(246,150)`:
     `(246+32, 150+31-96) = (278,85)` — **Derived** from the coordinate formula and
     `TMainForm.cpp:2283-2288`.)
   - **roof** (`TMainForm.cpp:2296-2305`):
     `BlitClipped(278, 134 - 64, roof_surface_106, rect(0,0,64,64))` =
     `BlitClipped(278, 70, ...)` → `(278,70)-(342,134)`, drawn after walls and therefore above the
     object/walls/actors on this tile.
5. **Pass 4 — overlay2**: none on this tile. (If present it would be drawn after the whole row
   loop at `(278+30-w/2, 134+30-h)`, `TMainForm.cpp:2310-2336`.)
6. **Post-map**: lighting calls are no-ops at darkness 255 (`TMainForm.cpp:1555,2343-2345`;
   `Gfx_alpha.cpp:1745-1753,1860-1864`); no own player; no tint if not low health/flashing
   (`TMainForm.cpp:2346-2370`). The final visible stacking on this tile is therefore:
   background → ground → shadow (alpha 48) → object → down wall → right wall → roof, with the
   layer-2 `overlay` (if any) and layer-8 `overlay2` (if any) above actors and the roof
   (`TMainForm.cpp:2239-2252,2308-2336`).

---

## Open questions

1. **NPC anchor change (0.0.28 `+319/+182` vs 0.3.29K `+309/+174`)** — Is the 10 px / 8 px shift
   intentional in 0.3.29K, or a decompilation/port artifact? (`game/Gfx_npcs.cpp:65-67` vs
   `TMainForm.cpp:2084-2085`.)
2. **NPC graphic 10 duplicate frame-offset assignment** — 0.3.29K sets `frame_offsets[10]` twice
   (`y=5`, then `x=-15,y=9`), while 0.0.28 has only `y=5` (`Sys_npcs.cpp:36-44` vs
   `game/Sys_npcs.cpp:42`). Which value was in the retail 0.3.29K binary?
3. **Map width/height convention** — the client loops inclusively to `width`/`height`
   (`TMainForm.cpp:1545-1554`), while `crates/eostudio-formats/src/emf.rs:110-113` notes the server adds one. Should the Rust
   renderer treat stored values as inclusive maxima (client behavior) or always add one? Real
   map data verification is needed.
   Inclusive. The server agrees (`eo-verity server/src/game/Mapcontrol.cpp:879`), and EO Studio's map model already stores the tile count as `stored + 1`; the renderer iterates `0..=stored`.
4. **Chest/board/jukebox art location — Resolved (F2): it is layer 1 `objects` (`gfx004`).**
   The loader clears `objects[x][y]` while parsing spec rows (`Mapprotection.cpp:239-269`), but
   reads the nine graphic layers afterwards (`Mapprotection.cpp:307-436`, layer 1 at
   `Mapprotection.cpp:326-336`), overwriting those zeros with the EMF object graphics. The
   viewport then draws layer 1 normally (`TMainForm.cpp:1709-1736`: `gfx004` resource
   `stored + 100` at `(screen_x + 30 - w/2, screen_y + 30 - h)`), which is where chest, board
   and jukebox art in retail maps comes from (for example `aeven_9` `(4,1)` chest spec with
   `objects = 21` → `gfx004` id `121`). No dedicated chest/board/jukebox sprite exists and no
   other graphic layer supplies it; a spec tile with a zero object cell has no art.
5. **Glows/lighting** — `map->glows` has no writer in the 0.3.29K tree and darkening is disabled by
   `ResetDarkness(255,255)` (`Mapprotection.h:79`; `Gfx_alpha.cpp:1819,1870`;
   `TMainForm.cpp:1555`). Was dynamic lighting intentionally stubbed out in 0.3.29K, and is the
   `kind`/`strength`/`tile_x`/`tile_y` structure of `MapGlow` even reachable from retail maps?
6. **"Jail" tile spec** — no `jail` spec or draw path exists in the client or EO Studio
   `TILE_SPECS` (`Mapobject.h:4-36`; `crates/eostudio-core/src/map.rs:219-258`). Is "jail" a server/script convention on
   top of a block/edge/`Passable` tile, or a missing spec? (F2's Specs layer draws every
   stored `TILE_SPECS` value 0..=36 from the map model; there is no jail kind to draw.)
7. **Width thresholds 250/120** — `is_animated` uses `>=250`/`>=120`, frame splitting uses
   `>250`/`>120` (`Gfx_tile.cpp:37,69-70`; `Gfx_wall.cpp:37,69-70`). Is exact-width 250/120 ever
   authored, and should a reimplementation preserve the whole-sheet-at-threshold quirk?
8. **Own-player second draw alpha 100** — the second pass passes `draw_buffered=true`, which routes
   through the 68×84 translucent buffer at alpha 100 (`TMainForm.cpp:2346-2352`;
   `Gfx_global_sprites.cpp:454-457,1259-1273,1338`). Confirm that the intended map render is a
   translucent own-sprite overlay, not a solid redraw.
9. **Exact EGF bitmap extraction behavior** — whether any retail 0.3.29K EGF contains bitmap pixel
   formats or alpha data beyond what `read_egf` returns (the map blend path is explicitly
   hand-written in `Gfx_alpha.cpp:2892-2918,3162-3185`; EGF decoding details are in `docs/egf.md`).
