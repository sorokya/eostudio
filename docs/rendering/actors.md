# Actor rendering in the Endless Online 0.3.29K client

This is the rendering reference for **actors**: map NPCs, player characters (map, paperdoll preview and slot previews), and the overlay elements drawn with them. It is written for a Rust reimplementation of an NPC/item record previewer and the map actor renderer.

## Source conventions and status marks

Citations use these short roots (all paths point to the sources below):

| Prefix | Actual source path |
|---|---|
| `K/` | [`eo-verity/client/game-0.3.29k/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k) |
| `V/` | [`eo-verity/client/game/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game) (0.0.28) |
| `S/` | [`eo-verity/server/src/game/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/server/src/game) |
| `P/` | `crates/eostudio-core/presets/0.3.x/` |

`K/Gfx_npc.cpp:70` means file `Gfx_npc.cpp`, line 70, under `client/game-0.3.29k/`. Every constant and formula below is **verified in code** unless it is explicitly labelled **inferred**. "Inferred" appears only for timing in wall-clock milliseconds (from the multimedia timer period) and for the effective result of the out-of-bounds attack-table index discussed in Open Questions.

EO Studio field names are from `P/npcs.toml` and `P/items.toml`. The client's own field names are given alongside them.

---

## 0. Common data: graphics libraries, fields, frames, transparency

### 0.1 Graphics libraries (`gfxNNN.egf`)

The client file name is `gfx\gfxNNN.egf`, where `NNN` is the library number padded to three digits (`K/Gfxprotection.cpp:671-679,683-696`). The relevant library numbers are:

| Library enum | Number | File | Used for | Citation |
|---|---:|---|---|---|
| `GfxLibrary_CharacterBodies` | 8 | `gfx008` | body/skin sheets, emote face sheet, kind sheet | `K/Fileprotection.h:31` |
| `GfxLibrary_MaleHair` / `FemaleHair` | 9 / 10 | `gfx009` / `gfx010` | hair layers (gender 1 / gender 0) | `K/Fileprotection.h:32-34`, `K/Sys_players.cpp:472-489` |
| `GfxLibrary_MaleBoots` / `FemaleBoots` | 11 / 12 | `gfx011` / `gfx012` | boots layers | `K/Fileprotection.h:35-36`, `K/Sys_players.cpp:475,484` |
| `GfxLibrary_MaleArmor` / `FemaleArmor` | 13 / 14 | `gfx013` / `gfx014` | armour layers | `K/Fileprotection.h:37-38`, `K/Sys_players.cpp:476,485` |
| `GfxLibrary_MaleHats` / `FemaleHats` | 15 / 16 | `gfx015` / `gfx016` | hat layers | `K/Fileprotection.h:39-40`, `K/Sys_players.cpp:477,486` |
| `GfxLibrary_MaleWeapons` / `FemaleWeapons` | 17 / 18 | `gfx017` / `gfx018` | weapon layers | `K/Fileprotection.h:41-42`, `K/Sys_players.cpp:478,487` |
| `GfxLibrary_MaleShields` / `FemaleShields` | 19 / 20 | `gfx019` / `gfx020` | shield/back-item layers | `K/Fileprotection.h:43-44`, `K/Sys_players.cpp:479,488` |
| `GfxLibrary_Npcs` | 21 | `gfx021` | NPC sprites | `K/Fileprotection.h:46`, `K/Gfx_mapnpcs.cpp:47,68` |
| `GfxLibrary_Shadows` | 22 | `gfx022` | map shadow/blend tiles (not per-actor shadows) | `K/Fileprotection.h:47`, `K/Gfx_mapblends.cpp:47,66` |
| `GfxLibrary_MapItems` | 23 | `gfx023` | item ground and inventory/paperdoll icons | `K/Fileprotection.h:48`, `K/Gfx_mapitems.cpp:77,123` |
| `GfxLibrary_GameInterface` | 2 | `gfx002` | HUD sheet, element icons, paperdoll background | `K/Fileprotection.h:25`, `K/Gfxprotection.h:59,68,78`, `K/Gfxprotection.cpp:653-654,658` |

All bitmap layers are transparent on **pure black** (`clBlack` = 0,0,0) unless explicitly pixel-keyed; sprites are blitted with the source colour key (`K/Gfx_player.cpp:92,112,130,150`, `K/Gfx_npc.cpp:108`, `K/Gfx_global_sprites.cpp:1295-1296`). The **hat** layers are the exception: their transparent colour is read from the source bitmap at pixel `(1,32)` (`K/Gfx_player.cpp:131,150`, `K/Gfxtransfers.cpp:49-59`).

**The finished player cell uses black as its colour key, not the hat's `(1,32)` colour.** The client never blits the hat straight to the map: it clears `front_sheet` and `back_sheet` to black and sets black as their colour key (`K/Gfx_player.cpp:53-83`), then draws every layer onto the hidden 68×84 sheet cell. Hat layers are copied pixel-keyed: pixels equal to their `(1,32)` colour are skipped, while every other pixel — including pure black — is copied opaque and **overwrites** hair, skin and armour already on the sheet (`K/Gfx_player.cpp:123-159`). The finished cell is then blitted to the map with the source colour key (`BlitFrame`, `K/Gfx_global_sprites.cpp:1226-1300,1295-1296`): black in the cell is skipped so the map shows through. A black hat pixel therefore **cuts away** what is underneath (that is how a hat hides hair); it is never a visible black box. A pixel in the hat's `(1,32)` colour leaves the layers underneath intact. The final cell blit also applies the mirror flag and the translucent `Alpha` or `Half` blend to the whole composed cell (`K/Gfx_global_sprites.cpp:417-445,1226-1339`). EO Studio composes the cell on the CPU in `BitmapSource::compose_cell` and blits that one cell with black keyed (`docs/rendering/actors.md` §2.2).

The game view clip rectangle used by the 0.3.29K sprite blitter is `(left, top, right, bottom) = (9, 8, 629, 308)` in the 640x480 client (`K/Gfx_global_sprites.cpp:29-32,1246-1300`). For mirrored sprites the left/right source clip amounts swap (`K/Gfx_global_sprites.cpp:1431-1488`). Both clients blit the ground, items, effects and HUD through `BlitClipped`, which adds the view corner `(9, 8)` to the caller's coordinates (`K/Gfx_game.cpp:132-133,410-424`; `V/Gfx_game.cpp:106-109,346-375`). Actor sprites are blitted straight to the full-screen offscreen surface, so their offset relative to a clipped ground tile loses `(9, 8)`; the per-place values are in §3.6.

### 0.2 Field names and which fields drive rendering

#### NPC / ENF (`P/npcs.toml`)

Client 0.3.29K reads ENF fields into `NpcValue` (`K/Npcvalue.h:10-35`, `K/Npcvalues.cpp:151-180`):

| EO Studio field | Client field | Rendering consequence | Citation |
|---|---|---|---|
| `graphic_id` | `NpcValue::graphic` | Selects the gfx021 sprite block (`40*g + 61`); must be `1..=240` or the NPC is not added | `K/Npcvalues.cpp:161`, `K/Sys_npcs.cpp:839-842`, `K/Sys_npcs.h:9` |
| `name` | `name` | Hover-label text and balloon sender name | `K/Packetproces.cpp:2294-2298`, `K/Sys_npcs.cpp:519-520`, `K/Sys_npcs.cpp:923` |
| `element` | `element` | Element icon in the hover label when the setting is on; element must be `1..6` | `K/Sys_npcs.cpp:519-520`, `K/Gfx_global_sprites.cpp:1492-1512`, `K/Gfx_playername.cpp:67-69` |
| `boss` | `boss` | Does **not** change the actor sprite. `boss >= 1` creates a boss health bar and two rank levels use `>=2`; `boss > 0` marks the map as having a boss for the HUD boss status icon | `K/Ctrl_bossbars.cpp:120-126`, `K/Ctrl_bossbar.cpp:89-94`, `K/Mapprotection.cpp:203-204` |
| `child` | `child` | Does **not** change the actor sprite; changes the minimap marker for aggressive/passive NPCs | `K/Gfx_interface.cpp:2849-2863` |
| `type` | `npc_type` | Does **not** change the actor sprite; selects minimap markers, interaction and targetability | `K/Gfx_interface.cpp:2849-2878`, `K/Sys_mouse.cpp:3147-3162` |
| `race` | `race` | Loaded but not used by any 0.3.29K sprite-drawing code | `K/Npcvalues.cpp:162`, `K/Npcvalue.h:15` |
| `hp`, combat stats | loaded | Not used to draw the actor; health bar percent arrives in packets and is scaled by `0.36` | `K/Npcvalues.cpp:166-179`, `K/Sys_npcs.cpp:749-768` |

There is no ENF "size" field. An NPC's frame width/height is the bitmap size of the first frame resource `40*g+61`; every frame in all four NPC sheets uses that same size (`K/Gfx_npc.cpp:59-90`).

Server side, the ENF record's graphical identity is not sent to the client: the server's nearby-NPC packet carries only map index, NPC id, tile position and direction (`S/Packets.cpp:7450-7469`), and the client looks up `npc_values->GetNpc(npc_id - 1)` to obtain `graphic` and `name` (`K/Packetproces.cpp:2288-2301`). The server loads ENF `graphic_id` into `NpcValue::graphic_id` (`S/Npcvalues.cpp:289-300`), and uses `boss`/`child` for spawn/bars and `element_weakness` for combat (`S/Npccontrol.cpp:73-87,426-448`).

#### Item / EIF (`P/items.toml`)

Two different EIF graphics must not be confused:

1. **Record icon/ground graphic** — EO Studio `graphic_id` (raw EIF two-byte `graphic` at `K/Itemvalues.cpp:157`). `ItemValues::GetGraphic` returns this raw value (`K/Itemvalues.cpp:352-357`), and the client subtracts one for the zero-based gfx023 item index (`K/Ctrl_paperdoll.cpp:954`, `K/Gfx_interface.cpp:2474`, `K/Gfx_game.cpp:824,1019`). This drives item inventory/paperdoll icons and ground items, **not** the worn actor sprite.
2. **Doll/equipment graphic** — EO Studio `spec1` (raw EIF three-byte `spec_value` at `K/Itemvalues.cpp:181`; described as "doll graphic" in `P/items.toml:339-346`). In the 0.3.29K client, the player record fields `boots`, `armor`, `hat`, `shield`, `weapon` are these packed doll graphic numbers, received directly in the player packet (`K/Packetproces.cpp:5170-5185`, `K/Sys_players.cpp:1810-1840`). The eo-verity server fills `boots_graphic_id`, `armor_graphic_id`, `hat_graphic_id`, `shield_graphic_id`, `weapon_graphic_id` from the item's `spec_value` (`S/Packets.cpp:8481-8486,8559-8564,8637-8642,8663-8668,8689-8694`). The server's `ItemValue` does not even store the EIF `graphic_id` parameter (`S/Itemvalue.h:44-88`, `S/Itemvalues.cpp:121-156`).

**Important discrepancy with the task wording:** the task calls the equipment value "the EIF graphic field". In 0.3.29K and eo-verity, the actor/paperdoll equipment value is EIF `spec_value` (EO Studio `spec1`), while EO Studio's `graphic_id` is the icon/ground graphic. A reimplementation should expose both: `graphic_id` for icons (`gfx023`) and `spec1` for actor equipment layers.

Other EIF fields relevant to actor rendering:

| EO Studio field | Client field | Rendering consequence | Citation |
|---|---|---|---|
| `type` | `type` | Selects the paperdoll slot / equipment category: Weapon 10, Shield 11, Armor 12, Hat 13, Boots 14 (others are not drawn on the actor) | `P/items.toml:19-50,101-110`, `K/Ctrl_paperdoll.cpp:103-231` |
| `spec1` | `spec_value` | Equipment doll graphic used by all layer resource formulas | `K/Itemvalues.cpp:181`, `S/Packets.cpp:8486,8564,8642,8668,8694` |
| `spec2` | `gender` (0.3.29K naming) | Armour gender check on equip (`GetGender`) | `K/Itemvalues.cpp:182,339-343`, `K/Ctrl_paperdoll.cpp:132-141`, `S/Itemvalues.cpp:269-279` |
| `subtype` | `subtype` | Client action gate treats subtype 1 as ranged bow and subtype 2 as arrows (`Ctrl_game.cpp:211-212`), but the **drawn ranged frames** are chosen by a fixed list of weapon doll graphics (`IsRangedWeapon`), not by `subtype` | `K/Itemvalues.cpp:384-390`, `K/Ctrl_game.cpp:211-212`, `K/Sys_weaponmap.cpp:57-65` |
| `size` | `size` | Sizes and offsets the paperdoll **icon box** only, not the worn sprite | `K/Ctrl_paperdoll.cpp:955,969,976,983,1004`, `K/Gfx_game.cpp:316-331` |
| `special` | `special` | Cursed items stay equipped; no visual layer change | `K/Ctrl_paperdoll.cpp:319,743`, `K/Itemvalues.cpp:368-374` |

`IsRangedWeapon` is true for weapon doll graphics `42 (Bow), 43 (Crossbow), 49 (Harp), 50 (Guitar), 58 (Gun), 73 (ScavBow)` (`K/Sys_weaponmap.h:8-19`, `K/Sys_weaponmap.cpp:57-65`).

### 0.3 Character orientation

The four facings are `Down = 0`, `Left = 1`, `Up = 2`, `Right = 3` (`K/Sys_player.h:18-25`). In both actor renderers:

- front sheet == Down-facing pixels; back sheet == Left-facing pixels (`K/Sys_players.cpp:621-625`, `K/Gfx_global_npcs.cpp:83-96`).
- directions `Up` and `Right` reuse `Left`/`Down` respectively with a horizontal mirror (`K/Gfx_global_sprites.cpp:468-477`, `K/Gfx_global_npcs.cpp:38-49`).
- The mirror flag is therefore: `Down=false`, `Left=false`, `Up=true`, `Right=true`.
- NPCs precompute `front_mirrored` and `back_mirrored` sheets at load time with `DDBLT_DDFX`/`FX=2` (`K/Gfx_npc.cpp:120-130`, `K/Gfx_global_npcs.cpp:85-110`); the 0.0.28 client instead sets `blt_fx->FX=2` at draw time (`V/Gfx_npcs.cpp:70-80`).

---

## 1. NPC sprites (`gfx021`)

### 1.1 Resource id and frame slots

For raw ENF `graphic_id = g`:

- Base resource id: **`R = 40*g + 61`** (`K/Gfx_mapnpcs.cpp:68`; same formula in `K/Gfx_mapnpcs.cpp:243`, `V/Sys_npcs.cpp:647`).
- Valid graphics in the client are `1 <= g <= 240` (`MAX_NPC_GRAPHICS = 240`, `K/Sys_npcs.h:9`; `AddNpc` rejects anything else, `K/Sys_npcs.cpp:841-842`). `graphic_id = 0` draws nothing.
- `P/npcs.toml:47-56` names the field `graphic_id` and documents the same `40*graphic_id+61` formula.
- `crates/eostudio-core/src/gfx_ids.rs:61-77` derives `npc_standing_frame(g) = 40*g+61` and tests `g=1 -> 101`, `g=34 -> 1421`, `g=240 -> 9661` (`gfx_ids.rs:209-216`). **No formula disagreement.** One nuance: `gfx_ids.rs` has no upper-bound check at 240, so it returns an id for `g > 240` that the 0.3.29K client will never request because `AddNpc` rejects it (`K/Sys_npcs.cpp:841-842`).

The loader requests frame resources with these exact offsets from `R` (`K/Gfx_mapnpcs.cpp:68-155`):

| Frame slot | Front (Down) | Back (Left) | Loaded when |
|---:|---:|---:|---|
| 0 | `R + 0` | `R + 2` | always (`K/Gfx_mapnpcs.cpp:78,83`) |
| 1 | `R + 1` | `R + 3` | only if `has_idle_animation[g-1]` (`K/Gfx_mapnpcs.cpp:89-103`) |
| 2 | `R + 4` | `R + 8` | always; loop frame 0 of 4 (`K/Gfx_mapnpcs.cpp:109-116`) |
| 3 | `R + 5` | `R + 9` | same loop |
| 4 | `R + 6` | `R + 10` | same loop |
| 5 | `R + 7` | `R + 11` | same loop |
| 6 | `R + 12` | `R + 14` | always (`K/Gfx_mapnpcs.cpp:123,128`) |
| 7 | `R + 13` | `R + 15` | always (`K/Gfx_mapnpcs.cpp:133,138`) |
| 8 | `R + 16` | `R + 17` | always (`K/Gfx_mapnpcs.cpp:143,148`) |

`NpcResource::CreateSheets` reads `R` to get `frame_width` and `frame_height`, then allocates four sheets `front_sheet`, `back_sheet`, `front_mirrored`, `back_mirrored`, each `frame_width * 8` wide and `frame_height` tall (`K/Gfx_npc.cpp:59-90`). **Frame slot 8 is written at `8 * frame_width` on an 8-frame-wide sheet** (`K/Gfx_npc.cpp:70,74,132-139`; `K/Gfx_mapnpcs.cpp:143-152`) — see Open Questions.

Pseudocode of the two load passes (`K/Gfx_mapnpcs.cpp:109-117,121-156`):

```
// walk pass
for frame = 0..3:
    LoadFrontFrame(frame+2, library, R + frame + 4)
    LoadBackFrame(frame+2, library, R + frame + 8)
    MirrorFrame(frame+2)
// attack pass
LoadFrontFrame(6, library, R + 12); LoadBackFrame(6, library, R + 14)
LoadFrontFrame(7, library, R + 13); LoadBackFrame(7, library, R + 15)
LoadFrontFrame(8, library, R + 16); LoadBackFrame(8, library, R + 17)
for f in 6..8: MirrorFrame(f)
```

Each frame is drawn onto its sheet with pure black transparent (`K/Gfx_npc.cpp:103-117`). Mirroring copies the frame rectangle from front/back into front_mirrored/back_mirrored with horizontal flip (`K/Gfx_npc.cpp:120-130`).

### 1.2 Placement, anchor, offsets, mirroring

The map draw call computes the NPC anchor (`K/TMainForm.cpp:2084-2085`):

```
npc_x = 32*x - 32*y + scroll_x + 309
npc_y = 16*x + 16*y + scroll_y + 174
DrawNpc(npc_x, npc_y, npc, shake_offset, npc_alpha)
```

The ground tile origin formula is the same in both clients: `(32*j - 32*i + scroll_x + 278, 16*j + 16*i + scroll_y + 134)` (`K/TMainForm.cpp:1589-1594`; `V/TMainForm.cpp:1063-1064`), and both clients blit ground tiles through `BlitClipped`, which adds the game view corner `(9, 8)` on screen (`K/Gfx_game.cpp:132-133,410-424`; `V/Gfx_game.cpp:106-109,346-375`). In 0.3.29K `DrawNpc` also goes through `BlitClipped` (`K/Gfx_global_npcs.cpp:203-210`), so relative to the blitted ground tile the NPC anchor is `(+31, +40)` (`309-278`, `174-134`). In 0.0.28 the NPC frame is blitted straight to `OffscreenSurface` (`V/Gfx_npcs.cpp:66-67,452-503`), so it does not receive the view corner: the anchor formula is `(32*x - 32*y + scroll_x + 319, 16*x + 16*y + scroll_y + 182)`, i.e. `(+32, +40)` relative to the ground on screen (`319-9-278`, `182-8-134`), not `(+41, +48)`.

`DrawNpc` takes the anchor and draws a `frame_width x frame_height` rectangle **bottom-centred on the anchor**, then applies the per-graphic offsets (`K/Gfx_global_npcs.cpp:23-49`):

```
x += x_offset                      // shake_offset
label_x = x
label_y = y - head_heights[g-1]
rect = (x - frame_width/2, y - frame_height, x + frame_width/2, y)
rect.top -= frame_offsets[g-1].y
rect.bottom -= frame_offsets[g-1].y
if direction > Left:               // Up or Right, mirrored
    mirrored = true
    rect.left -= frame_offsets[g-1].x
    rect.right -= frame_offsets[g-1].x
else:
    mirrored = false
    rect.left += frame_offsets[g-1].x
    rect.right += frame_offsets[g-1].x
```

So `frame_offsets.y` always lifts the sprite upward by the stored amount; `frame_offsets.x` moves it right for Down/Left and left for Up/Right. `head_heights` only affects label/balloon/health/damage positions, not the sprite rectangle (`K/Gfx_global_npcs.cpp:33-34`).

Sheets by facing (`K/Gfx_global_npcs.cpp:83-96,100-110,151-165,173-187`):

| Direction | Sheet | Mirrored |
|---:|---|---|
| 0 Down | `front_sheet` | no |
| 1 Left | `back_sheet` | no |
| 2 Up | `back_mirrored` | yes |
| 3 Right | `front_mirrored` | yes |

### 1.3 State selection and frame index

`DrawNpc` chooses the first matching state in this order (`K/Gfx_global_npcs.cpp:50-188`):

1. **Attacking** if `npc.attacking && npc.attack_frame <= 3` (`K/Gfx_global_npcs.cpp:50`):
   - `attack_frame = npc.attack_frame + 6`; if `>= 7`, clamp to `7` (`K/Gfx_global_npcs.cpp:52-57`). Thus `attack_frame 0 -> frame 6` (first attack frame), `attack_frame 1..3 -> frame 7` (second attack frame).
   - When clamped to 7 (attack_frame >= 1), apply the attack offset `A = attack_frame_offsets[g-1]` (`K/Gfx_global_npcs.cpp:58-81`):
     - `label_x` and rect left/right: mirrored direction subtracts `A.x`; non-mirrored adds `A.x` (`K/Gfx_global_npcs.cpp:58-69`).
     - rect top/bottom and `label_y`: Down/Right subtracts `A.y`; Left/Up adds `A.y` (`K/Gfx_global_npcs.cpp:70-81`). Note this y sign differs from the base `frame_offsets.y` rule.
   - The attack branch always blits opaque alpha `255` (`K/Gfx_global_npcs.cpp:86-96`).
2. **Alt attack** if `npc.alt_attacking && npc.alt_attack_frame <= 2` (`K/Gfx_global_npcs.cpp:98`): draws frame **8** with no offsets and alpha `255`; sets `label_x = -1` (`K/Gfx_global_npcs.cpp:98-111`). The code later tests `label_x != 1` (not `!= -1`) for the health bar (`K/Gfx_global_npcs.cpp:191`), so in the literal client an alt-attacking NPC with a health bar still issues a health-bar draw at `x = -1`; damage numbers likewise use `label_x = -1` (`K/Gfx_global_npcs.cpp:189-199`). See Open Questions.
3. **Walking** if `npc.walking` (`K/Gfx_global_npcs.cpp:113`): applies the walk offset table below to rect and label positions, then draws frame `npc.walk_frame + 2` (`K/Gfx_global_npcs.cpp:151-165`). The sheet/mirror is chosen by `npc.direction`; the movement offsets use `npc.walk_direction` (`K/Gfx_global_npcs.cpp:115-165`).
4. **Standing/idle** otherwise (`K/Gfx_global_npcs.cpp:167-187`): `stand_frame = 1` iff `npc.idle_frame > 1` else `0` (`K/Gfx_global_npcs.cpp:169-172`).

Walk offset formulas for rect and labels (`K/Gfx_global_npcs.cpp:113-150`), with `w = walk_frame`:

| `walk_direction` | x adjustment (left/right and `label_x`) | y adjustment |
|---:|---|---|
| 0 Down | `+32 - (8*w + 8)` | rect top/bottom `-= 16 - (4*w + 4)`; `label_y = 4*w + label_y - 12` (`K/Gfx_global_npcs.cpp:142-150`). |
| 1 Left | `+32 - (8*w + 8)` | `+16 - (4*w + 4)` for rect and label (`K/Gfx_global_npcs.cpp:115-123`) |
| 2 Up | `= 8*w + old - 24` | rect: `-= 4*w - 12`; label_y `+= 16 - (4*w + 4)` (`K/Gfx_global_npcs.cpp:124-132`) |
| 3 Right | `= 8*w + old - 24` | rect: `= 4*w + old - 12`; label_y `= 4*w + label_y - 12` (`K/Gfx_global_npcs.cpp:133-141`) |

For Down, the label formula `4*w + label_y - 12` equals `label_y - (16 - (4*w+4))`, so both are the same `4*w - 12` adjustment (`K/Gfx_global_npcs.cpp:144-149`).

### 1.4 Animate state machines and timing

`Npcs::Animate` runs on every 20th fast-timer tick (`K/TMainForm.cpp:1347-1354`). The fast timer is a 6 ms multimedia periodic timer (`K/TMainForm.cpp:500-502`), so one animation pass is nominally **120 ms** (inferred: nominal period `20 * 6 ms`; the OS timer can jitter).

- **Idle animation** (`K/Sys_npcs.cpp:345-353`):
  ```
  if has_idle_animation[g-1]:
      idle_frame++                     // unsigned char
      if idle_frame > 3: idle_frame = 255
      if idle_frame == 0 or idle_frame == 2: redraw = true
  ```
  Starting from 0 (`K/Sys_npc.cpp:36,79`), the standing values cycle `1, 2, 3, 255, 0` (unsigned wrapping from 255 to 0). Since `255 > 1`, the standing-frame test `if (idle_frame > 1) stand_frame = 1` draws frame 1 on three of the five passes (`2,3,255`) and frame 0 on two (`1,0`) (`K/Gfx_global_npcs.cpp:169-172`). The cycle is nominally 600 ms (inferred from 5 passes x 120 ms).
- **Walk** (`K/Sys_npcs.cpp:375-398`): `walk_start` sets `walk_frame = -1`, copies target tile/direction, `walking = true`; in the same pass walking increments `-1 -> 0`. Four pass values `0,1,2,3` are drawn, and the fifth pass sets `walking = false` (`K/Sys_npcs.cpp:387-396`). Each pass is one walk frame, nominally 120 ms; a step occupies 5 passes = 600 ms nominal (inferred).
- **Attack** (`K/Sys_npcs.cpp:399-419`): starts at `attack_frame = -1`, increments to `0,1,2,3` over four passes; the fifth pass resets and clears `attacking`. Frame 6 is drawn on `attack_frame == 0`, frame 7 with attack offsets on `1..3`.
- **Alt attack** (`K/Sys_npcs.cpp:421-442`): same counter sequence `0,1,2,3`; frame 8 is drawn for `0..2`, pass value `3` falls through to the standing branch, and the fifth pass clears `alt_attacking`. So frame 8 is visible for 3 passes.
- **Effect frames** advance one per pass (`K/Sys_npcs.cpp:362-374`), not part of the actor sprite itself.

### 1.5 Alpha and special graphics

NPC opacity is computed in `TMainForm.cpp` before `DrawNpc` (`K/TMainForm.cpp:2081-2101`):

- Default: `npc_alpha = -1` (as a `char`, passed to `unsigned char alpha` in `BlitNpcFrame`; `-1` becomes `255` -> opaque) (`K/TMainForm.cpp:2086`, `K/Gfx_global_npcs.cpp:203-211`).
- Dying: if `death_countdown > 1 && death_countdown < 10`, `alpha = 25 * death_countdown`; otherwise `alpha = '\n'` (= 10) (`K/TMainForm.cpp:2087-2093`). Death countdown starts at 9 (`K/Sys_npcs.cpp:673`) and decrements in `Animate` (`K/Sys_npcs.cpp:480-484`).
- Special wraith graphics: `NpcGraphic_Wraith = 85`, `NpcGraphic_CursedMask = 99`, `NpcGraphic_AncientWraith = 171` (`K/Tmainform.h:67-71`) use `alpha = random(40) + 24`, or `'Z'` = 90 while attacking or alt-attacking (`K/TMainForm.cpp:2094-2100`).
- `BlitNpcFrame` blits opaque when `alpha >= 255`, otherwise `BlitClippedAlpha(..., alpha)` (`K/Gfx_global_npcs.cpp:203-211`). The walking and standing branches pass the computed `alpha`; the attack and alt-attack branches pass literal `255` (`K/Gfx_global_npcs.cpp:86-96,103-110,153-165,176-187`).

NPCs are not drawn when `npc.hidden` is true (`K/TMainForm.cpp:2079`).

### 1.6 Per-graphic offset table (`g` = graphic_id, index = `g-1`)

All 240 entries are zero-initialized (`K/Sys_npcs.cpp:17-21`); only indices `0..=169` are assigned (`K/Sys_npcs.cpp:22-319`). Therefore **graphics 171..240 have frame offset (0,0), attack offset (0,0), head height 0, and no idle animation**. Index 10 is assigned twice: the second assignment wins (`x=-15, y=9`) (`K/Sys_npcs.cpp:36-44`). Verified constants from `K/Sys_npcs.cpp:22-319`:

| idx (g=idx+1) | frame x | frame y | attack x | attack y | head | idle |
|---:|---:|---:|---:|---:|---:|:---:|
| 0 (1) | 0 | 16 | 0 | 0 | 4 |  |
| 1 (2) | 0 | 18 | -6 | -3 | 0 |  |
| 2 (3) | 0 | 16 | -8 | -4 | 0 |  |
| 3 (4) | 0 | 18 | -8 | -4 | 50 |  |
| 4 (5) | -2 | 7 | -8 | -4 | 20 |  |
| 5 (6) | 0 | 8 | -6 | -3 | 10 |  |
| 6 (7) | -2 | 6 | -4 | -2 | 12 |  |
| 7 (8) | 0 | 0 | -2 | -1 | 75 |  |
| 8 (9) | -4 | 6 | -4 | -2 | 30 |  |
| 9 (10) | 1 | -1 | -6 | -3 | 8 |  |
| 10 (11) | -15 | 9 | -4 | -2 | 40 |  |
| 11 (12) | 0 | 15 | -6 | -3 | 33 |  |
| 12 (13) | 0 | 13 | 2 | -2 | 10 |  |
| 13 (14) | -4 | 10 | -2 | -4 | 53 |  |
| 14 (15) | -1 | 17 | 0 | 0 | 40 |  |
| 15 (16) | 0 | 14 | -6 | -3 | 45 |  |
| 16 (17) | 0 | 14 | -6 | -3 | 45 |  |
| 17 (18) | 0 | 14 | -6 | -3 | 45 |  |
| 18 (19) | 0 | 11 | -6 | -3 | 49 |  |
| 19 (20) | 0 | 7 | 0 | 0 | 40 |  |
| 20 (21) | -2 | 17 | -10 | -5 | 40 |  |
| 21 (22) | 0 | 11 | 0 | 0 | 45 | yes |
| 22 (23) | 0 | 17 | 0 | 0 | 40 |  |
| 23 (24) | 0 | 17 | 0 | 0 | 40 |  |
| 24 (25) | 0 | 6 | 0 | 0 | 50 | yes |
| 25 (26) | -2 | 11 | -6 | -3 | 0 |  |
| 26 (27) | 0 | 9 | 0 | 0 | 12 | yes |
| 27 (28) | -4 | 16 | 0 | 0 | 42 | yes |
| 28 (29) | 0 | 7 | -6 | -3 | 0 |  |
| 29 (30) | -10 | 13 | -8 | -4 | 42 |  |
| 30 (31) | 0 | 13 | -8 | -4 | 42 |  |
| 31 (32) | 0 | 17 | 0 | 0 | 40 |  |
| 32 (33) | 0 | 17 | 0 | 0 | 40 |  |
| 33 (34) | 0 | 17 | 0 | 0 | 40 |  |
| 34 (35) | -5 | 17 | -6 | -3 | 40 |  |
| 35 (36) | -5 | 17 | -6 | -3 | 40 |  |
| 36 (37) | -5 | 17 | -6 | -3 | 40 |  |
| 37 (38) | -1 | 12 | -6 | -3 | 0 |  |
| 38 (39) | -1 | 12 | -6 | -3 | 0 |  |
| 39 (40) | -1 | 12 | -6 | -3 | 0 |  |
| 40 (41) | -1 | 12 | -6 | -3 | 0 |  |
| 41 (42) | -1 | 12 | -6 | -3 | 0 |  |
| 42 (43) | -1 | 12 | -6 | -3 | 0 |  |
| 43 (44) | -1 | 12 | -6 | -3 | 0 |  |
| 44 (45) | -1 | 12 | -6 | -3 | 40 |  |
| 45 (46) | -3 | 10 | -6 | -3 | 42 |  |
| 46 (47) | 0 | 10 | -6 | -3 | 66 |  |
| 47 (48) | 6 | 10 | -6 | -3 | 66 |  |
| 48 (49) | -9 | 13 | -6 | -3 | 68 |  |
| 49 (50) | 4 | 10 | -6 | -3 | 82 | yes |
| 50 (51) | 0 | 13 | -10 | -5 | 59 | yes |
| 51 (52) | 0 | 1 | -4 | -2 | 48 | yes |
| 52 (53) | -2 | 17 | 0 | 0 | 40 |  |
| 53 (54) | 0 | 14 | 0 | 0 | 28 |  |
| 54 (55) | -3 | 4 | -3 | -2 | 13 | yes |
| 55 (56) | -3 | 4 | -3 | -2 | 13 | yes |
| 56 (57) | -3 | 4 | -3 | -2 | 13 | yes |
| 57 (58) | 0 | 18 | -8 | -4 | 42 | yes |
| 58 (59) | 0 | 16 | -8 | -4 | 44 | yes |
| 59 (60) | -3 | 6 | -6 | -3 | 10 |  |
| 60 (61) | 0 | 0 | -12 | -6 | 10 |  |
| 61 (62) | -3 | 11 | -8 | -4 | 10 |  |
| 62 (63) | -3 | 11 | -8 | -4 | 10 |  |
| 63 (64) | 0 | 15 | -12 | -6 | 41 | yes |
| 64 (65) | 3 | 12 | -8 | -4 | 23 |  |
| 65 (66) | -1 | 8 | -10 | -5 | 53 |  |
| 66 (67) | 0 | 12 | -4 | -2 | 28 |  |
| 67 (68) | 0 | 6 | -4 | -2 | 93 |  |
| 68 (69) | 0 | 20 | 0 | 0 | 48 | yes |
| 69 (70) | -1 | 17 | -8 | -4 | 18 |  |
| 70 (71) | -2 | 10 | -6 | -3 | 24 |  |
| 71 (72) | 1 | 14 | 0 | 0 | 20 |  |
| 72 (73) | -3 | 13 | -8 | -4 | 55 |  |
| 73 (74) | 0 | 16 | -4 | -2 | 22 |  |
| 74 (75) | -1 | 17 | -6 | -3 | 37 | yes |
| 75 (76) | -1 | 16 | -4 | -2 | 41 |  |
| 76 (77) | -2 | 10 | 0 | 0 | 14 |  |
| 77 (78) | -2 | 10 | 0 | 0 | 14 |  |
| 78 (79) | 0 | 15 | 0 | 0 | 41 | yes |
| 79 (80) | 0 | 5 | -8 | -4 | 31 |  |
| 80 (81) | -3 | 15 | -6 | -3 | 44 | yes |
| 81 (82) | -2 | 18 | 0 | 0 | 40 |  |
| 82 (83) | -2 | 17 | 0 | 0 | 40 |  |
| 83 (84) | -2 | 18 | 0 | 0 | 40 |  |
| 84 (85) | 0 | 18 | -10 | -5 | 50 | yes |
| 85 (86) | -2 | 14 | 0 | 0 | 43 | yes |
| 86 (87) | -4 | 11 | -8 | -4 | 40 |  |
| 87 (88) | 1 | 12 | -10 | -5 | 54 |  |
| 88 (89) | 0 | -4 | 0 | 0 | 43 | yes |
| 89 (90) | 1 | 6 | -8 | -4 | 54 | yes |
| 90 (91) | -14 | 14 | -3 | -2 | 64 |  |
| 91 (92) | 0 | 13 | -6 | -4 | 21 |  |
| 92 (93) | -9 | 14 | 0 | 0 | 55 | yes |
| 93 (94) | -9 | 14 | 0 | 0 | 50 | yes |
| 94 (95) | -7 | 9 | 0 | 0 | 32 |  |
| 95 (96) | -1 | 18 | -6 | -3 | 46 | yes |
| 96 (97) | -2 | 14 | -4 | -2 | 46 |  |
| 97 (98) | -1 | 20 | -8 | -4 | 50 | yes |
| 98 (99) | 0 | 17 | -6 | -3 | 68 | yes |
| 99 (100) | 0 | 17 | -6 | -3 | 30 |  |
| 100 (101) | 0 | 17 | -6 | -3 | 30 |  |
| 101 (102) | 0 | 15 | 0 | 0 | 84 | yes |
| 102 (103) | 0 | 16 | -10 | -5 | 48 |  |
| 103 (104) | 0 | 15 | -8 | -4 | 60 |  |
| 104 (105) | 0 | 15 | -8 | -4 | 70 | yes |
| 105 (106) | 0 | 13 | -6 | -3 | 30 |  |
| 106 (107) | -31 | 4 | -4 | -2 | 138 |  |
| 107 (108) | 0 | 6 | -10 | -5 | 12 |  |
| 108 (109) | -2 | 16 | 0 | 0 | 43 |  |
| 109 (110) | -2 | 17 | -6 | -3 | 59 | yes |
| 110 (111) | 0 | 17 | -6 | -3 | 17 | yes |
| 111 (112) | 4 | 6 | -6 | -3 | 30 | yes |
| 112 (113) | 1 | 7 | 0 | 0 | 6 |  |
| 113 (114) | 0 | 17 | -4 | -2 | 44 | yes |
| 114 (115) | -6 | 16 | -6 | -3 | 42 | yes |
| 115 (116) | 0 | 18 | 0 | 0 | 40 | yes |
| 116 (117) | -2 | 15 | 0 | 0 | 32 | yes |
| 117 (118) | -6 | 15 | -4 | -2 | 47 | yes |
| 118 (119) | -1 | 13 | -6 | -3 | 15 |  |
| 119 (120) | -3 | 19 | -8 | -4 | 19 |  |
| 120 (121) | -1 | 16 | -2 | -1 | 10 | yes |
| 121 (122) | 0 | 18 | -8 | -4 | 58 | yes |
| 122 (123) | 0 | 4 | 0 | 0 | 65 |  |
| 123 (124) | -4 | 9 | -10 | -5 | 71 |  |
| 124 (125) | 0 | 0 | 0 | 0 | 88 |  |
| 125 (126) | 0 | 20 | -10 | -5 | 58 | yes |
| 126 (127) | -4 | 12 | -14 | -5 | 36 | yes |
| 127 (128) | -5 | 17 | -4 | -2 | 36 |  |
| 128 (129) | 0 | 7 | 0 | 0 | 32 | yes |
| 129 (130) | 0 | 15 | -10 | -5 | 5 |  |
| 130 (131) | -1 | 16 | -8 | -4 | 16 |  |
| 131 (132) | -2 | 5 | -8 | -4 | 40 |  |
| 132 (133) | -2 | 5 | -6 | -3 | 47 |  |
| 133 (134) | 0 | 18 | -10 | -5 | 80 | yes |
| 134 (135) | 0 | 18 | 0 | 5 | 41 |  |
| 135 (136) | -2 | 19 | -4 | -2 | 22 |  |
| 136 (137) | 0 | 18 | -8 | -4 | 45 |  |
| 137 (138) | 0 | 18 | -6 | -3 | 26 |  |
| 138 (139) | 0 | 17 | -6 | -3 | 32 |  |
| 139 (140) | 0 | 18 | -2 | -1 | 65 | yes |
| 140 (141) | 0 | 16 | -6 | -3 | 25 |  |
| 141 (142) | 0 | 18 | -2 | -1 | 20 | yes |
| 142 (143) | 0 | 16 | -6 | -3 | 40 |  |
| 143 (144) | -3 | 8 | 0 | 0 | 52 |  |
| 144 (145) | 0 | 19 | -6 | -3 | 48 |  |
| 145 (146) | 0 | 19 | -6 | -3 | 69 |  |
| 146 (147) | 0 | 10 | 0 | 0 | 32 |  |
| 147 (148) | -4 | 16 | -6 | -3 | 37 | yes |
| 148 (149) | 2 | 6 | 0 | 0 | 98 |  |
| 149 (150) | -1 | 18 | -6 | -3 | 48 |  |
| 150 (151) | -2 | 1 | -2 | 1 | 18 |  |
| 151 (152) | 0 | 10 | -8 | -2 | 27 |  |
| 152 (153) | -2 | 13 | -6 | -9 | 39 |  |
| 153 (154) | 0 | 15 | -6 | -3 | 13 |  |
| 154 (155) | 0 | 16 | -6 | -3 | 18 |  |
| 155 (156) | 0 | 15 | -6 | -3 | 32 |  |
| 156 (157) | 0 | 6 | -8 | -4 | 58 | yes |
| 157 (158) | 0 | 15 | 0 | 0 | 74 | yes |
| 158 (159) | -11 | 18 | 0 | 0 | 57 | yes |
| 159 (160) | -4 | 18 | 0 | 0 | 45 | yes |
| 160 (161) | 0 | 0 | 0 | 0 | 65 | yes |
| 161 (162) | -1 | 10 | -8 | -4 | 15 |  |
| 162 (163) | 0 | 8 | -6 | -3 | 12 |  |
| 163 (164) | 0 | 15 | -8 | -4 | 10 |  |
| 164 (165) | 0 | 13 | 0 | 0 | 10 |  |
| 165 (166) | 0 | 18 | 0 | 0 | 32 | yes |
| 166 (167) | 0 | 14 | -6 | -3 | 22 |  |
| 167 (168) | 0 | 15 | -8 | -4 | 15 |  |
| 168 (169) | 0 | 4 | -8 | -4 | 19 |  |
| 169 (170) | 0 | 19 | -8 | -4 | 17 |  |

In the 0.3.29K draw code, the attack offset is written as `frame_offsets[npc.graphic + 239]` (`K/Gfx_global_npcs.cpp:60-80`), not `attack_frame_offsets[npc.graphic - 1]`. The struct declares `frame_offsets[240]` immediately followed by `attack_frame_offsets[240]` (`K/Sys_npcs.h:20-21`), each element four bytes (`short x; short y;`, `K/Sys_npcs.h:11-15`), so `frame_offsets[g + 239]` is element `240 + (g - 1)` in a contiguous layout = `attack_frame_offsets[g - 1]` (inferred layout alias; the C++ is formally out of bounds). 0.0.28 writes `attack_frame_offsets[npc.graphic - 1]` explicitly (`V/Gfx_npcs.cpp:111-129`). A reimplementation should use the attack table directly.

### 1.7 Map depth order for actors

Both lists are kept sorted by `y` ascending, then `x` ascending, using an exchange/bubble sort (`Players::SortByPosition`, `K/Sys_players.cpp:1663-1690`; `Npcs::SortByPosition`, `K/Sys_npcs.cpp:807-836`). The map render loop visits tile rows and columns (`n` outer, `ii` inner); per tile it draws players before NPCs, advancing a cursor in each sorted list (`K/TMainForm.cpp:1636-1750,1738-1989,1991-2192`). The own player is drawn once more, half-translucently, over map effects after darkness (`K/TMainForm.cpp:2343-2351`). Name labels/balloons/emotes are drawn later by `DrawNameLabel` (`K/TMainForm.cpp:2389`, `K/Gfx_global_sprites.cpp:1344-1428`).

---

## 2. Player paperdoll and actor frames

### 2.1 Inputs, libraries, and layer graphic numbers

A player's actor appearance inputs are the character fields `gender` (0 female, 1 male), `skin`, `hair_style`, `hair_color`, and the equipment doll graphic values `boots`, `armor`, `hat`, `shield`, `weapon` (`K/Sys_player.h:159-181`, `K/Sys_players.cpp:542-549`, `K/Packetproces.cpp:5170-5185`). `GetStandFrameRect` and `GetHeadRect` clamp `skin > 11` to 11 (`K/Gfx_global_sprites.cpp:125-126,280-281`); the other body crop getters do not clamp `skin` (for example `K/Gfx_global_sprites.cpp:135-154`). There is no race field in this client's player rendering.

Libraries per gender (`K/Sys_players.cpp:470-511`; numbers from `K/Fileprotection.h:31-44`):

| Layer | Gender 1 (male) | Gender 0 (female) |
|---|---|---|
| hair | `gfx009` (`MaleHair`) | `gfx010` (`FemaleHair`) |
| boots | `gfx011` (`MaleBoots`) | `gfx012` (`FemaleBoots`) |
| armor | `gfx013` (`MaleArmor`) | `gfx014` (`FemaleArmor`) |
| hat | `gfx015` (`MaleHats`) | `gfx016` (`FemaleHats`) |
| weapon | `gfx017` (`MaleWeapons`) | `gfx018` (`FemaleWeapons`) |
| shield | `gfx019` (`MaleShields`) | `gfx020` (`FemaleShields`) |
| body / face / kind | `gfx008` (`CharacterBodies`) for both | `gfx008` for both |

Base resource formulas (`K/Sys_players.cpp:542-549`):

| Layer | Base resource | Valid if | `MIN_PAPERDOLL_RESOURCE` |
|---|---:|---|---:|
| hair | `h = 40 * hair_style + 4 * hair_color + 61` | `101 <= h <= 10000`, else disabled | `101` (`K/Sys_players.h:20-21`) |
| boots | `b = 40 * boots + 61` | `101 <= b <= 10000` | same |
| armor | `a = 50 * armor + 51` | `101 <= a <= 10000` | same |
| hat | `t = 10 * hat + 91` | `101 <= t <= 10000` | same |
| weapon | `w = 100 * weapon + 1` | `101 <= w <= 10000` | same |
| shield | `s = 50 * shield + 51` | `101 <= s <= 10000` | same |

The range test sets any out-of-range base to 0 so no layer is drawn (`K/Sys_players.cpp:554-566`). Note `hair_style = 0` gives `h = 4*hair_color + 61 <= 97`, so it is disabled (bald); a valid hair style begins at 1 with colour 0 (`h=101`). `hair_color` has no explicit clamp in the formula (`K/Sys_players.cpp:544`).

Special state flags (`K/Sys_players.cpp:567-588`, enums `K/Sys_player.h:27-65`):

- `hair_over_hat = true` if `hat` is `7..15` (inclusive: `FirstHairOverHat=7` through `DragonMask=15`) **or** `hat ∈ {32 FrogHead, 33 Pilotte, 48 Glasses, 50 MedicCap}` (`K/Sys_players.cpp:568-572`). Hair is drawn *after* the hat in that case.
- `hair_hidden = true` if `hat ∈ 16..21` (inclusive: `BlackHood` through `ChainmailHat`) **or** `hat ∈ {25,26,28,30,31,34,35,36,37,38,40,41,44,46,47}` (`K/Sys_players.cpp:573-581`). Hair base and top are not drawn.
- `back_shield = true` if `shield ∈ {10 GoodWings, 11 Bag, 14 NormalArrows, 15 FrostArrows, 16 FireArrows, 18 GoodForceWings, 19 FireForceWings}` (`K/Sys_players.cpp:582-586`, enum `K/Sys_player.h:55-65`). These are worn on the back; normal shields are held in front.
- `kind_skin = true` if `skin ∈ {8, 9, 11}` (`K/Sys_players.cpp:587-588`).

All these tests compare the **raw equipment doll graphic value** (`hat`, `shield`, etc. from EIF `spec1`), not item id or item type (`K/Sys_players.cpp:568-586`, `K/Packetproces.cpp:5170-5185`).

### 2.2 Player sheet layout and body crop formulas

Each player owns two composited sheets:

- `front_sheet` and `back_sheet`: **748 x 84** = **11 frame slots**, each **68 x 84** (`PLAYER_FRAME_WIDTH=68`, `K/Gfx_player.h:25`, `K/Gfx_player.cpp:25-30,216-224`). Slot rect is `(68*frame, 0, 68*frame+68, 84)` (`K/Gfx_player.cpp:216-224`).
- `emote_strip`: 143 x 14, 11 faces of 13 x 14 (`K/Gfx_player.cpp:31-34,227-235`).
- `name_tag_surface`: 240 x 26 (`K/Gfx_player.cpp:35-38`).

Both sheets are cleared to black, the transparent colour (`K/Gfx_player.cpp:78-83`, `K/Gfx_player.cpp:53-54`). The slot meanings are (`K/Gfx_player.h:4-17`):

| Slot | Name | Content |
|---:|---|---|
| 0 | `PlayerFrame_Stand` | standing |
| 1..4 | `PlayerFrame_Walk1..Walk4` | walking steps 0..3 |
| 5 | `PlayerFrame_Attack1` | melee attack frame 0 |
| 6 | `PlayerFrame_Attack2` | melee attack frame 1 (plus top weapon layer) |
| 7 | `PlayerFrame_SpellCast` | spell cast |
| 8 | `PlayerFrame_ChairSit` | sitting on chair |
| 9 | `PlayerFrame_FloorSit` | sitting on floor |
| 10 | `PlayerFrame_RangedAttack` | ranged attack (bows/guns/etc.) |

**Front sheet always contains Down-facing pixels; back sheet always contains Left-facing pixels.** The loader passes `FacingDirection_Down` to `Get*FrameRect` for front and `FacingDirection_Left` for back (`K/Sys_players.cpp:621-625`, `K/Sys_players.cpp:1052-1057`). Mirroring is applied only when the finished sheet frame is blitted to the map.

Layer drawing onto a sheet slot uses:

- `DrawFrontLayer` / `DrawBackLayer`: load bitmap from `(library, resource_id)`, transparent colour black, `DrawAt(sheet, 68*slot + x_offset, y_offset)` (`K/Gfx_player.cpp:85-121`).
- `DrawFrontLayerPixelKeyed` / `DrawBackLayerPixelKeyed`: same but transparent colour = source pixel `(1,32)` (`K/Gfx_player.cpp:123-159`).
- `DrawFrontLayerFrom` / `DrawBackLayerFrom`: `BltFast(68*slot + x_offset, y_offset, source_sheet, &source_rect, SRCCOLORKEY)` (`K/Gfx_player.cpp:161-173`).

After all layers are composed, the finished 68×84 cell is drawn once with black as the source colour key and the final mirror/blend flags. Components must not draw each layer as a separate scene sprite: black hat pixels have to overwrite the layers underneath on the hidden cell before that final keyed blit, or they appear as a black box instead of cutting through to the map (`K/Gfx_player.cpp:78-83`, `K/Gfx_global_sprites.cpp:1226-1300`).

Body graphics come from `gfx008` bitmap resources (`K/Gfxprotection.h:87-98`, `K/Gfxprotection.cpp:923-938`, `K/Fileprotection.h:31`):

| Resource id | Sheet | Crop helper | Frame size | Formula (facing is already 0 or 1 when called by loader) |
|---:|---|---|---|---|
| 101 | `StandSheet` | `GetStandFrameRect(g, facing, skin)` | 18 x 58 | `left=36*g+18*facing`, `top=58*clamp(skin,0,11)` (`K/Gfx_global_sprites.cpp:115-132`) |
| 102 | `WalkSheet` | `GetWalkFrameRect(g, facing, skin, step)` | 26 x 61 | `left=26*clamp(step,0,3)+208*g+104*facing`, `top=61*skin` (`K/Gfx_global_sprites.cpp:135-154`) |
| 103 | `AttackSheet` | `GetAttackFrameRect(g, facing, skin, frame)` | 24 x 58 | `left=24*clamp(frame,0,1)+96*g+48*facing`, `top=58*skin` (`K/Gfx_global_sprites.cpp:157-176`) |
| 104 | `SpellCastSheet` | `GetSpellCastCellRect(g, facing, skin)` | 18 x 62 | `left=36*g+18*facing`, `top=62*skin` (`K/Gfx_global_sprites.cpp:179-194`) |
| 105 | `ChairSitSheet` | `GetChairSitFrameRect(g, facing, skin)` | 24 x 52 | `left=48*g+24*facing`, `top=52*skin` (`K/Gfx_global_sprites.cpp:197-212`) |
| 106 | `FloorSitSheet` | `GetFloorSitFrameRect(g, facing, skin)` | 24 x 43 | `left=48*g+24*facing`, `top=43*skin` (`K/Gfx_global_sprites.cpp:215-230`) |
| 107 | `RangedAttackSheet` | `GetRangedAttackFrameRect(g, facing, skin)` | 25 x 58 | `left=50*g+25*facing`, `top=58*skin` (`K/Gfx_global_sprites.cpp:233-248`) |
| 108 | `FaceSheet` | `GetFaceStripRect(g, skin)` | 143 x 14 strip | `top=168*g + 14*skin`, `bottom=top+14` (`K/Gfx_global_sprites.cpp:250-258`) |
| 109 | `KindSheet` | `GetKindFrameRect(unused, column, skin)` | 24 x 43 | row = 0, or 1 if `skin==9`, or 2 if `skin>=11`; `left=24*column`, `top=43*row` (`K/Gfx_global_sprites.cpp:261-274`) |

The facing mapping in all body getters maps `facing=2 -> 1` (Up uses Left) and `facing=3 -> 0` (Right uses Down) (`K/Gfx_global_sprites.cpp:118-124` and each getter). In normal sheet building the loader only calls them with 0 or 1, so the formulas above are directly usable with `facing=0` for front and `facing=1` for back.

Sheet bitmap sizes in the 0.3.29K client (`K/Gfx_global_sprites.cpp:41-80`):

| Sheet | Size | Reason |
|---|---:|---|
| `stand_sheet` | 72 x 696 | 2 genders x 2 facings x 18; 12 skins x 58 |
| `walk_sheet` | 416 x 732 | 2 genders x 2 facings x 4 frames x 26; 12 skins x 61 |
| `attack_sheet` | 192 x 696 | 2 x 2 x 2 frames x 24; 12 x 58 |
| `spell_cast_sheet` | 72 x 744 | 2 x 2 x 18; 12 x 62 |
| `chair_sit_sheet` | 96 x 624 | 2 x 2 x 24; 12 x 52 |
| `floor_sit_sheet` | 96 x 516 | 2 x 2 x 24; 12 x 43 |
| `ranged_attack_sheet` | 100 x 696 | 2 x 2 x 25; 12 x 58 |
| `face_sheet` | 143 x 336 | 2 genders x 12 skins x 14 |
| `kind_sheet` | 96 x 129 | 4 columns x 24, 3 rows x 43 |

EO Studio lists one `gfx008` Character Bodies entry per skin row present in the
loaded `StandSheet` (`rows = height / 58`): the older client art is 406 px tall
(7 skins) and 0.3.29K is 696 px tall (12 skins; `docs/rendering/actors.md` §2.2,
`Gfx_global_sprites.cpp:115-132`). Skins 8, 9 and 11 add the kind-sheet layer.
| `translucent_buffer` | 68 x 84 | one player frame |

`GetHeadRect(g, skin)` is `left=36*g, top=58*skin, right=left+15, bottom=top+16` with `skin` clamped to 11; `GetHeadAndNeckRect` adds 6 to bottom for gender 0, 4 for gender 1 (`K/Gfx_global_sprites.cpp:277-298`), used by the barber style grid (`K/Gfx_barber.cpp:126-127`).

### 2.3 Layer composition order by action

In the tables below, `front` columns are applied to the **front_sheet** at frame slot `slot`, and `back` columns to **back_sheet** at the same slot. Pixel offsets `(x,y)` are the layer's `x_offset,y_offset` inside `68*slot + x`. Every layer condition also requires its library handle to be non-zero; the code wraps each layer in `library_open && resource >= 101` checks (`K/Sys_players.cpp:606-673` and all action blocks below). "Skip if inactive" means the base resource range test failed.

Notation: `H`, `B`, `A`, `T`, `W`, `S` are the base resources in §2.1; `G` = gender (0/1); `kind` = `kind_skin`; `back` = `back_shield`. `Color` = black transparent; `Pixel` = transparent source pixel `(1,32)`. All offsets verified from the cited lines.

#### 2.3.1 Standing (`slot 0`)

Verified in `K/Sys_players.cpp:589-673`:

| Order | Layer and condition | Front sheet `(gfx, resource, offset)` | Back sheet `(gfx, resource, offset)` |
|---:|---|---|---|
| 1 | kind body front if `kind`: gfx008 res109, crop `GetKindFrameRect(G, col 0, skin)` | gfx008 res109 at `(39, 17-G)` | — |
| 2 | back-worn shield front if `back` | gfx shield `S` at `(18,0)` | — |
| 3 | weapon if active | `W` at `(0,0)` | `W+1` at `(0,0)` |
| 4 | hair base if active and `!hair_hidden` | `H` at `(28,7)` | `H+2` at `(28,7)` |
| 5 | body: gfx008 res101, crop `GetStandFrameRect` | crop `(G, Down, skin)` at `(34, G+19)` | crop `(G, Left, skin)` at `(34, G+19)` |
| 6 | boots if active | `B` at `(26,56)` | `B+1` at `(26,56)` |
| 7 | armor if active | `A` at `(26,7)` | `A+1` at `(26,7)` |
| 8 | hair top if active, `!hidden && !over_hat` | `H+1` at `(28,7)` | `H+3` at `(28,7)` |
| 9 | hat if active, **Pixel** | `T` at `(28,4)` | `T+2` at `(28,4)` |
| 10 | late hair if active and `over_hat` | `H+1` at `(28,7)` | `H+3` at `(28,7)` |
| 11 | kind body back if `kind && !back`: gfx008 res109, crop `GetKindFrameRect(G, col 1, skin)` | — | `(39, 17-G)` |
| 12 | normal shield if active and `!back` | `S` at `(19,34)` | `S+1` at `(19,34)` |
| 13 | back-worn shield rear if active and `back` | — | `S+1` at `(18,0)` |
| 14 | kind body back if `kind && back`: crop col 1 | — | `(39, 17-G)` |

The literal kind-front call is `DrawFrontLayerFrom(PlayerFrame_Stand, 39, 17 - i->gender, kind_sheet, crop)` (`K/Sys_players.cpp:602-605`); the corresponding back call is at `K/Sys_players.cpp:657-660,670-673`.

#### 2.3.2 Walking (`slots 1..4`, one per step `0..3`)

The loader fills slots 1,2 in one block (`K/Sys_players.cpp:822-995`) and slots 3,4 in the tail block (`K/Sys_players.cpp:997-1164`). Slot number `k ∈ {1,2,3,4}` corresponds to walk step `k-1`. The only offset difference between the two blocks is the kind-layer y offset: `17-G` for `k=1,2` (`K/Sys_players.cpp:838,955,985`), `18-G` for `k=3,4` (`K/Sys_players.cpp:1011-1012,1122,1152`). All other offsets are identical.

| Order | Layer and condition | Front sheet | Back sheet |
|---:|---|---|---|
| 1 | kind front if `kind`: gfx008 res109, crop `GetKindFrameRect(G,0,skin)` | offset `(39, block_y)` where `block_y=17-G` (k1..2) or `18-G` (k3..4) | — |
| 2 | back-worn shield front if `back` | `S` at `(18,1)` | — |
| 3 | weapon if active: front `W+k+1`, back `W+k+5` | `(0,0)` | `(0,0)` |
| 4 | hair base if active `!hidden` | `H` at `(28,8)` | `H+2` at `(28,8)` |
| 5 | body: gfx008 res102, crop `GetWalkFrameRect(G, Down/Left, skin, k-1)` | offset `(30-G, G+19)` | offset `(30, G+19)` |
| 6 | boots if active: front `B+k+1`, back `B+k+5` | `(26,56)` | `(26,56)` |
| 7 | armor if active: front `A+k+1`, back `A+k+5` | `(26,7)` | `(26,7)` |
| 8 | hair top if active `!hidden && !over_hat` | `H+1` at `(28,8)` | `H+3` at `(28,8)` |
| 9 | hat if active, **Pixel** | `T` at `(28,5)` | `T+2` at `(28,5)` |
| 10 | late hair if active `over_hat` | `H+1` at `(28,8)` | `H+3` at `(28,8)` |
| 11 | kind back if `kind && !back`: crop `GetKindFrameRect(G,1,skin)` | — | offset `(39, block_y)` |
| 12 | normal shield if active `!back`: front `S+k+1`, back `S+k+5` | `(19,34)` | `(19,34)` |
| 13 | back-worn shield rear if active `back` | — | `S+1` at `(18,1)` |
| 14 | kind back if `kind && back`: crop col1 | — | `(39, block_y)` |

Sources: `K/Sys_players.cpp:835-988` (slots 1,2) and `K/Sys_players.cpp:1008-1156` (slots 3,4). Body front/back call lines: `K/Sys_players.cpp:875-886` and `1046-1057`.

#### 2.3.3 Attack, melee and ranged (`slots 5,6,10`)

The whole block is `K/Sys_players.cpp:1165-1439`. `ranged` means `IsRangedWeapon(player.weapon)` (`K/Sys_weaponmap.cpp:57-65`).

Common early layers:

| Order | Layer and condition | Front sheet | Back sheet |
|---:|---|---|---|
| 1 | kind front if `kind`: gfx008 res109. Attack1 crop col2 at `(40,18-G)`; Attack2 crop col0 at `(41,18-G)`; RangedAttack crop col2 at `(43,16-G)` | slots 5,6,10 | — |
| 2 | back-worn shield front if `back`: Attack1 `S+2` at `(18,0)`; if `!ranged` Attack2 `S+2` at `(18,0)` | slots 5/6 | — |
| 3 | weapon if active: Attack1 front `W+12` / back `W+14` at `(0,0)`; if `!ranged`, Attack2 front `W+13` / back `W+15` at `(0,0)` | slots 5/6 | slots 5/6 |
| 4 | hair base if active `!hidden`: Attack1 `H`/`H+2` at `(28,7)`; if `!ranged`, Attack2 front `H` at `(26,12-G)`, back `H+2` at `(2G+26,8)` | slots 5/6 | slots 5/6 |
| 5 | body attack: Attack1 gfx008 res103 crop `GetAttackFrameRect(G,Down/Left,skin,0)` at `(30-G,G+19)`; if `!ranged`, Attack2 crop `GetAttackFrameRect(G,Down/Left,skin,1)` at `(G+32,G+19)` | slots 5/6 | slots 5/6 |
| 6 | boots if active: Attack1 front `B` / back `B+1` at `(26,56)`; if `!ranged`, Attack2 front `B+10` / back `B+11` at `(26,56)` | slots 5/6 | slots 5/6 |
| 7 | armor if active: Attack1 front `A+12` / back `A+14` at `(26,7)`; if `!ranged`, Attack2 front `A+13` / back `A+15` at `(26,7)` | slots 5/6 | slots 5/6 |
| 8 | hair top if active `!hidden && !over_hat`: Attack1 `H+1`/`H+3` at `(28,7)`; if `!ranged`, Attack2 front `H+1` at `(26,12-G)`, back `H+3` at `(2G+26,8)` | slots 5/6 | slots 5/6 |
| 9 | hat if active, **Pixel**: Attack1 `T`/`T+2` at `(28,4)`; if `!ranged`, Attack2 front `T` at `(26,9-G)`, back `T+2` at `(2G+26,5)` | slots 5/6 | slots 5/6 |
| 10 | late hair if active `over_hat`: same offsets as hair top, resources `H+1`/`H+3` | slots 5/6 | slots 5/6 |
| 11 | kind back if `kind && !back`: Attack1 crop col3 at `(40,17-G)`, Attack2 crop col1 at `(41,17-G)` | — | slots 5/6 |
| 12 | normal shield if active `!back`: Attack1 front `S+12` / back `S+14` at `(19,34)`; if `!ranged`, Attack2 front `S+13` / back `S+15` at `(19,34)` | slots 5/6 | slots 5/6 |
| 13 | back-worn shield rear if active `back`: back `S+3` at `(18,0)` for Attack1, and Attack2 if `!ranged` | — | slots 5/6 |
| 14 | kind back if `back` (same crops/offsets as row 11) | — | slots 5/6 |

Then the melee/ranged split (`K/Sys_players.cpp:1341-1436`):

- **If `!ranged`**:
  - extra top weapon layer on Attack2: front `W+16` at `(0,0)` (`K/Sys_players.cpp:1341-1347`).
- **If `ranged`** (RangedAttack slot 10):
  - back-worn shield front, if `back`: `S+2` at `(21,0)` (`K/Sys_players.cpp:1350-1353`).
  - hair base if active `!hidden`: front `H` at `(2-2G+31, 7-(1-G))`; back `H+2` at `(2-2G+29, 7)` (`K/Sys_players.cpp:1354-1361`).
  - weapon if active (ranged condition also true): front `W+17`, back `W+18` at `(0,0)` (`K/Sys_players.cpp:1362-1370`).
  - body: gfx008 res107, crop `GetRangedAttackFrameRect(G,Down/Left,skin)`; front offset `(30-G,G+19)`, back `(30-G,G+19)` (`K/Sys_players.cpp:1371-1376`).
  - boots if active: front `B+10` at `(27-G,56)`, back `B+11` at `(27-4G,56)` (`K/Sys_players.cpp:1377-1384`).
  - armor if active: front `A+20`, back `A+21` at `(26,7)` (`K/Sys_players.cpp:1385-1392`).
  - hair top if active `!hidden && !over_hat`: same offsets as ranged hair base, resources `H+1`/`H+3` (`K/Sys_players.cpp:1393-1400`).
  - hat if active **Pixel**: front `T` at `(33-2G, G+3)`, back `T+2` at `(31-4G+2G = 31-2G, 4)` (`K/Sys_players.cpp:1401-1408`).
  - late hair if active `over_hat`: same resources/offsets as ranged hair top (`K/Sys_players.cpp:1409-1416`).
  - back-worn shield rear if active `back`: back `S+3` at `(21 - item_shift, 1)` where `item_shift = 2 if G==1 else 0` (`K/Sys_players.cpp:1417-1426`).
  - kind back if `kind`: gfx008 res109 crop `GetKindFrameRect(G,3,skin)` at `(42 - kind_shift, 17-G)` where `kind_shift = 2 if G==1 else 0` (`K/Sys_players.cpp:1427-1435`).

#### 2.3.4 Spell cast (`slot 7`)

Verified in `K/Sys_players.cpp:1445-1538`:

| Order | Layer and condition | Front sheet | Back sheet |
|---:|---|---|---|
| 1 | kind front if `kind`: gfx008 res109, crop `GetKindFrameRect(G,0,skin)` | `(39,17-G)` | — |
| 2 | back-worn shield front if `back` | `S` at `(18,0)` | — |
| 3 | weapon if active | `W+10` at `(0,0)` | `W+11` at `(0,0)` |
| 4 | hair base if active `!hidden` | `H` at `(28,7)` | `H+2` at `(28,7)` |
| 5 | body: gfx008 res104, crop `GetSpellCastCellRect(G,Down/Left,skin)` | `(34,G+15)` | `(34,G+15)` |
| 6 | boots if active | `B` at `(26,56)` | `B+1` at `(26,56)` |
| 7 | armor if active | `A+10` at `(26,7)` | `A+11` at `(26,7)` |
| 8 | hair top if active `!hidden && !over_hat` | `H+1` at `(28,7)` | `H+3` at `(28,7)` |
| 9 | hat if active, **Pixel** | `T` at `(28,4)` | `T+2` at `(28,4)` |
| 10 | late hair if active `over_hat` | `H+1` at `(28,7)` | `H+3` at `(28,7)` |
| 11 | kind back if `kind && !back`: crop col1 | — | `(39,17-G)` |
| 12 | normal shield if active `!back` | `S+10` at `(19,34)` | `S+11` at `(19,34)` |
| 13 | back-worn shield rear if active `back` | — | `S+1` at `(18,0)` |
| 14 | kind back if `kind && back`: crop col1 | — | `(39,17-G)` |

#### 2.3.5 Sitting on chair (`slot 8`) and on floor (`slot 9`)

Both slots are filled together whenever any sitting/start-sit state is active (`K/Sys_players.cpp:682-821`). **No weapon and no normal hand-held shield are drawn in either sitting frame; only back-worn shields (`back_shield`) are drawn.** Verified in `K/Sys_players.cpp:695-813`.

Chair (`slot 8`):

| Order | Layer and condition | Front sheet | Back sheet |
|---:|---|---|---|
| 1 | kind front if `kind`: gfx008 res109 crop `GetKindFrameRect(G,0,skin)` | `(39,23-G)` | — |
| 2 | back-worn shield front if `back` | `S` at `(18,6)` | — |
| 3 | hair base if active `!hidden` | `H` at `(28,13)` | `H+2` at `(28,13)` |
| 4 | body gfx008 res105 crop `GetChairSitFrameRect(G,Down/Left,skin)` | `(29-G,27-G)` | `(28,27-G)` |
| 5 | boots if active | `B+12` at `(26,55)` | `B+13` at `(26,48)` |
| 6 | armor if active | `A+16` at `(26,7)` | `A+17` at `(26,7)` |
| 7 | hair top if active `!hidden && !over_hat` | `H+1` at `(28,13)` | `H+3` at `(28,13)` |
| 8 | hat if active, **Pixel** | `T` at `(28,10)` | `T+2` at `(28,10)` |
| 9 | late hair if active `over_hat` | `H+1` at `(28,13)` | `H+3` at `(28,13)` |
| 10 | back-worn shield rear if active `back` | — | `S+1` at `(18,6)` |
| 11 | kind back if `kind`: crop col1 | — | `(39,23-G)` |

Floor (`slot 9`):

| Order | Layer and condition | Front sheet | Back sheet |
|---:|---|---|---|
| 12 | kind front if `kind`: crop col0 | `(39,24-G)` | — |
| 13 | back-worn shield front if `back` | `S` at `(18,6)` | — |
| 14 | hair base if active `!hidden` | `H` at `(28,13)` | `H+2` at `(G+30,13)` |
| 15 | body gfx008 res106 crop `GetFloorSitFrameRect(G,Down/Left,skin)` | `(29-G,27-G)` | `(29,27-G)` |
| 16 | boots if active | `B+14` at `(G+25,G+48)` | `B+15` at `(27,41)` |
| 17 | armor if active | `A+18` at `(G+25,7)` | `A+19` at `(27,7)` |
| 18 | hair top if active `!hidden && !over_hat` | `H+1` at `(28,13)` | `H+3` at `(G+30,13)` |
| 19 | hat if active, **Pixel** | `T` at `(28,10)` | `T+2` at `(G+30,10)` |
| 20 | late hair if active `over_hat` | `H+1` at `(28,13)` | `H+3` at `(G+30,13)` |
| 21 | back-worn shield rear if active `back` | — | `S+1` at `(21,6)` |
| 22 | kind back if `kind`: crop col1 | — | `(39,24-G)` |

Note row 21 is `(21,6)` and resource `S+1` in 0.3.29K; 0.0.28 used `(18,6)` and `S+2` (`V/Sys_players.cpp:877-879`).

#### 2.3.6 Kind-skin layers summary (`skin = 8, 9, 11`)

`kind_skin` is true for exactly 8, 9 and 11 (`K/Sys_players.cpp:587-588`); `GetKindFrameRect(G, column, skin)` selects row 0 for 8, row 1 for 9, row 2 for 11, and columns 0..3, each 24x43 (`K/Gfx_global_sprites.cpp:260-274`). All kind layers use gfx008 resource 109 (`BodyBitmap_KindSheet`, `K/Gfxprotection.h:97`). Front layers are drawn early (before body); back layers are drawn late (after hat/armor) except the attack back layers are after the late hair block. Offsets and crops are in the action tables above and at: stand `K/Sys_players.cpp:602-605,657-660,670-673`; chair `696-698,748-751`; floor `752-755,810-813`; walk `835-841,952-958,982-988,1008-1014,1119-1125,1147-1156`; attack front `1176-1187`, back `1302-1310,1332-1340,1427-1435`; cast `1456-1459,1512-1515,1527-1530`.

#### 2.3.7 Which sheet offsets the client actually draws

The layer tables above reuse a few resources across actions. For captions,
frame previews and tooltips these are the only offsets the 0.3.29K client ever
draws for each graphic type:

- **Hair** (`gfx009`/`gfx010`, stride 40 = 10 colours x 4 frames): offsets 0/2
  are the front/back base layers `H`/`H+2`, and 1/3 the front/back top layers
  `H+1`/`H+3`. All four are reused in every action (`K/Sys_players.cpp:589-1538`).
- **Hats** (`gfx015`/`gfx016`, stride 10): only `T` (offset 0, front) and `T+2`
  (offset 2, back) are drawn, in every action. Offsets 1 and 3-9 are never
  used (`K/Sys_players.cpp:649-652`, and the matching hat calls in every block).
- **Boots** (stride 40): offsets 0-15 (stand 0/1, walk 2-9, attack 2 10/11,
  chair sit 12/13, floor sit 14/15); 16-39 are unused. Offsets 0/1 are also
  reused in Attack 1 and Cast; 10/11 are also used by the ranged attack.
- **Armor** (stride 50): offsets 0-21 (stand, walk, cast 10/11, attack 12-15,
  chair 16/17, floor 18/19, ranged 20/21); 22-49 are unused.
- **Weapons** (stride 100): a non-ranged weapon draws offsets 0-16 (stand/walk/
  cast/melee attack 1/2 and the top layer 16); offsets 17/18 (ranged attack) and
  19-99 are unused. A ranged weapon (`IsRangedWeapon`: graphics 42, 43, 49, 50,
  58, 73) draws offsets 0-11 for stand/walk/cast plus 17/18 for the ranged
  attack; offsets 12-16 and 19-99 are never shown because the ranged attack
  branch never blits slots 5/6 (`K/Gfx_global_sprites.cpp:484-541`).
- **Shields** (stride 50, normal): offsets 0-15 (stand, walk, cast, attack 1/2);
  16-49 are unused. A back-worn shield (graphics 10, 11, 14, 15, 16, 18, 19)
  reuses only offsets 0/1 for standing, walking, casting and sitting (front and
  back sheets) and 2/3 for the front and rear view in every attack; its offsets
  4-49 are unused (`K/Sys_players.cpp:582-586,606-669,695-809,835-988,1165-1536`).
- **NPCs** (`gfx021`, stride 40): offsets 0-17 (stand 0/2, idle 1/3 only when
  `has_idle_animation[g-1]` is set, walk 4-11, attack 12-15, alt attack 16/17);
  offsets 18-39 are never loaded (`K/Gfx_mapnpcs.cpp:78-152`).
- **Effects** (`gfx024`, stride 3): offsets 0/1/2 are the base, blend and solid
  layers; a layer is loaded and drawn only when the magic mapper enables it
  (`K/Gfx_effect.cpp:79-105`, `K/Sys_magicmap.cpp:119-169`).

### 2.4 Final player blit: destination rect, mirror, clipping, depth

`SpriteGlobalGraphics::DrawPlayer` computes the full-screen anchor (`K/Gfx_global_sprites.cpp:464-477`; the same formula is in 0.0.28 at `V/Gfx_sprites.cpp:495-498`):

```
screen_x = 32*x - 32*y + scroll_x + 310 + shake_offset
screen_y = 16*x + 16*y + scroll_y + 102
if direction >= Up:  blt_fx->FX = 2; is_mirrored = true
else:                blt_fx->FX = 0; is_mirrored = false
```

`BlitFrame` clips against `(9, 8)-(629, 308)` but blits directly at these full-screen coordinates (`K/Gfx_global_sprites.cpp:1226-1300`). Because the ground tile is blitted through `BlitClipped` and gains `(9, 8)`, the character anchor relative to the ground tile origin formula is `(310-9-278, 102-8-134) = (+23, -40)`, not `(+32, -32)` (`docs/rendering/actors.md` §3.6).

`blt_fx->FX = 2` is a horizontal mirror of the source frame within the destination rectangle (`DDBLT_DDFX`, `K/Gfx_global_sprites.cpp:1229-1235,1294-1299`); `is_mirrored` swaps left/right source clipping (`K/Gfx_global_sprites.cpp:1465-1488`).

Action priority is strictly: **attack > cast > jump > walk > sit on floor > sit on chair > stand** (`K/Gfx_global_sprites.cpp:480-1175`; each block only runs if previous `idle` is still true, and the final block runs if `idle || draw_standing`).

Destination rectangles relative to `(screen_x, screen_y)` (`Gfx_global_sprites.cpp` line ranges cited):

| State | Frame slot(s) | Rect before mirror `(+18 x if direction > Left)` | Citation |
|---|---|---|---|
| Stand / stand-fallback | 0 | `(-34,-18) .. (+34,+66)`; add `+18` to left/right if `player->direction > Left` | `K/Gfx_global_sprites.cpp:1118-1134` |
| Walk | `walk_frame + 1` (1..4) | Left: `x - 2 - (8w+8) .. x + 66 - (8w+8)`; y `sy - 3 - (4w+4) .. sy + 81 - (4w+4)`. Up: `x = 8w + sx - 58 .. 8w + sx + 10`; same y as Left. Right: same x as Up; `y = 4w + sy - 31 .. 4w + sy + 53`. Down: same x as Left; same y as Right. Then add `+18` left/right if `player->direction > Left` | `K/Gfx_global_sprites.cpp:871-912` |
| Melee attack frame 0 | 5 | base `(-34,-18)..(+34,+66)` (then right-shift if `attack_direction > Left`) | `K/Gfx_global_sprites.cpp:546-591` |
| Melee attack frames 1..3 | 6 | Left/Up attack direction: `sx-40 .. sx+28`; Down/Right: `sx-28 .. sx+40`; Down/Right top/bottom `sy-17..sy+67`; Left/Up `sy-19..sy+65`; then `+18` x if `attack_direction > Left` | `K/Gfx_global_sprites.cpp:543-590` |
| Ranged attack frames 1,2 | 10 | Same expanded rect as melee frame>=1, plus: for Left/Up add `+1` to top/bottom; for Left add `+2` to left/right; for Up subtract `2` from left/right; then add `+18` if `attack_direction > Left` | `K/Gfx_global_sprites.cpp:484-536` |
| Ranged attack frames 0,3 | draws standing (slot 0) | `draw_standing = true` -> stand rect/slot 0 | `K/Gfx_global_sprites.cpp:540-541,1118-1134` |
| Spell cast frames 0..2 | 7 | base `(-34,-18)..(+34,+66)`; add `+18` x if `cast_direction > Left` | `K/Gfx_global_sprites.cpp:679-704` |
| Spell cast frame 3 | draws standing (slot 0) | `draw_standing = true` | `K/Gfx_global_sprites.cpp:704,1118-1134` |
| Floor sit | 9 | x `-34..+34`; top/bottom front (Down/Right) `sy-5..sy+79`; back (Left/Up) `sy-2..sy+82`; add `+18` x if `direction > Left` | `K/Gfx_global_sprites.cpp:985-1008` |
| Chair sit | 8 | x `-34..+34`; front top/bottom `sy-10..sy+74`; back `sy-8..sy+76`; add `+18` x if `direction > Left` | `K/Gfx_global_sprites.cpp:1052-1075` |

The sheet chosen for the blit is always by the direction variable shown in the table: `front_sheet` for Down or Right, `back_sheet` for Left or Up (`K/Gfx_global_sprites.cpp:530-536,584-590,693-699,907-912,995-1007,1062-1074,1129-1134`). In normal animation flows `direction`, `walk_direction`, `attack_direction` and `cast_direction` are set equal when an action starts (`K/Sys_players.cpp:156-165,199-205,281-287`), so one facing value may be used by a previewer; if a previewer allows them to differ, the code uses `walk_direction`/`attack_direction`/`cast_direction` for rect selection and `player->direction` for the top-level mirror flag and sheet choice.

BlitFrame clipping (view `(9,8)-(629,308)`) is at `K/Gfx_global_sprites.cpp:1226-1300`. It also adds a light (`AddLight`) at `(dest.left+17, dest.bottom-14,100,100)` for mirrored directions or `(dest.left+34, dest.bottom-14,100,100)` for non-mirrored (`K/Gfx_global_sprites.cpp:1239-1245`). `draw_buffered` (dying/hiding/unhiding/hidden players, `K/TMainForm.cpp:1846-1849`) blits to a 68x84 translucent buffer and draws it at alpha 100 (`K/Gfx_global_sprites.cpp:1260-1292,1304-1339`, `K/TMainForm.cpp:1846-1849`).

`DrawPlayerAt` for the barber preview uses the same stand frame 0 and rect/mirror rules, unclipped and translucent, with the caller's screen point (`K/Gfx_global_sprites.cpp:417-445`). In 0.3.29K the barber draws that preview at `window_x+350, window_y+50` (`K/Gfx_game.cpp:906-913`); in 0.0.28 it was `+250,+50` (`V/Gfx_game.cpp:819-845`).

### 2.5 Player animation state counters and timing

The client also runs `Players::Animate()` on every 20th fast-timer tick (`K/TMainForm.cpp:1352`), nominally 120 ms per pass (inferred from 6 ms timer, `K/TMainForm.cpp:500-502,1347`).

- **Walk**: 4 visible steps `walk_frame = 0,1,2,3`, one per pass; the 5th pass clears `walking` and resets to 0 (`K/Sys_players.cpp:186-198`). Nominal 600 ms per tile step (inferred).
- **Attack**: `attack_frame` is `-1` at start, then `0,1,2,3` on successive passes; the 5th pass clears `attacking` (`K/Sys_players.cpp:199-205,250-280`). For a melee weapon: frame 0 -> sheet slot 5; frames 1..3 -> sheet slot 6 with lunge rect; for a ranged weapon: frames 1,2 -> sheet slot 10, frames 0,3 -> standing slot 0 (`K/Gfx_global_sprites.cpp:480-595`). Harp/Guitar (weapon values 49/50) also trigger emote id 15 when attack_frame becomes 1 (`K/Sys_players.cpp:264-271`).
- **Spell cast**: `cast_frame` `-1` at start then `0,1,2,3`; 5th pass clears `casting` (`K/Sys_players.cpp:281-298`). Frame <= 2 draws slot 7; frame 3 draws standing (`K/Gfx_global_sprites.cpp:679-704`).
- **Jump**: `jump_frame` `-1` then `0,1,2,3`, 5th pass clears (`K/Sys_players.cpp:144-185`): `jumping` block increments while `jump_frame <= 2`, else resets; y lift extra `-14` on frames 0/2 and `-22` on frame 1 for sprite and health/damage (`K/Gfx_global_sprites.cpp:726-869`). Jump body uses slot 1 (`GetFrameRect(1)`) (`K/Gfx_global_sprites.cpp:773-778`).
- **Sit / stand / jump / walk**: start flags wait until their sheet is loaded (`K/Sys_players.cpp:144,156,199-205,206-249,281-287`); standing up clears sitting flags (`K/Sys_players.cpp:235-249`).
- **Sitting offset**: `GetAnimatedPosition` adds `+14` y (chair) or `+19/+21` y and `±3` x (floor) for overlays (`K/Sys_player.cpp:206-225`), but the sprite draw rect above uses its own `screen_y -10/+74` (chair) and `screen_y -5/+79` (floor) formulas (`K/Gfx_global_sprites.cpp:995-1008,1062-1074`).
- **Health bar/damage timers**: `ShowDamage` sets `damage_timer = 8`, decremented once per pass (`K/Sys_players.cpp:2508-2526,326-335`); `ShowBar` sets bar width `(int)(percent * 0.36)` (`K/Sys_players.cpp:2543-2564`).

### 2.6 Barber hair-style grid and preview

In 0.3.29K `Gfx_barber.cpp` draws a 16-cell hair style sheet:

- `style = 16 * page` initially; loop while `style_count > style && shown < 16` (`K/Gfx_barber.cpp:94-100`).
- Cell: `column = shown % 8`, `row_y = 36 * (shown / 8)`, `source` rect `(0,5)-(28,32)` and for `gender==0` bottom `+2` -> `(0,5)-(28,34)` (`K/Gfx_barber.cpp:102-113`).
- Back resource = `40*style + 4*hair_color + 101`; front resource = `40*style + 4*hair_color + 102` (`K/Gfx_barber.cpp:114,128`). Note this differs by +40 from the player layer formula's +61 because the style grid draws whole hair bitmaps from the top-left of the resource block (its own 40-stride block base `+101/102`).
- The back resource is blitted into `styles_surface` at `(31*column+6, 2*gender+row_y)` (`K/Gfx_barber.cpp:122-123`), then the head+neck crop from `stand_sheet` at `(column*22 + 12 + column*9, (2*gender+7)+row_y)` (`K/Gfx_barber.cpp:102-107,125-127`), then front resource at the same hair position (`K/Gfx_barber.cpp:135-136`). `shown++` only after front loads (`K/Gfx_barber.cpp:137-140`); `style++` every pass (`K/Gfx_barber.cpp:142`).
- The window draws the style surface at `window_x+26, window_y+32` and the full preview player at `window_x+350, window_y+50` (`K/Gfx_game.cpp:906-913`).

`Ctrl_barber` opens with style count at least 20 and `style_page = 0`, then calls `RenderHairStyles` (`K/Ctrl_barber.cpp:30-64`). Clicking style row `8*row+column` sets `hair_style = 8*row + column + 16*style_page + 1` (`K/Ctrl_barber.cpp:159-172`).

---

## 3. Other things drawn with an actor

### 3.1 Shadows under actors

There is **no per-actor shadow sprite**. The client's `SHOWSHADOWS` setting draws map **blend tiles** from `gfx022` over the ground and under all sprites (`K/TMainForm.cpp:1584-1611`, `K/Configuration.cpp:64,543-545`). Each map blend tile graphic id `b` is loaded from `gfx022` resource **`b + 100`** (`K/Gfx_mapblends.cpp:47,66`). It is drawn at alpha 48 at the ground tile origin shifted `(-24,-12)`:

```
shadow_x = scroll_x + 32*m - 32*blend_y + 278
shadow_y = scroll_y + 16*m + 16*blend_y + 134
if shaking: shadow_x += shake_offset
BlitClippedAlpha(shadow_x - 24, shadow_y - 12, blend_surface, rect, 48)
```
(`K/TMainForm.cpp:1593-1606`). That is the only shadow drawing found in the actor/map path; it is map-authored, not generated from the actor's silhouette.

### 3.2 Name tags, hover labels, text labels, and elements

**Font:** all actor labels use `Fonts` face 1 = `"MS Sans Serif"`, size 8, not bold/italic (`K/Fonts.cpp:60-78`, `K/Fonts.cpp:9-23`). Face 0 would be Arial and face 2 Forte (`K/Fonts.cpp:65-73`). Text drawing is `TextOut(x,y)` into the target surface (`K/Fonts.cpp:60-84`). `TColor` values are Windows `0x00BBGGRR`; displayed RGB is shown in parentheses below.

**Player hover label** (`ShowNameLabel`/`PlayerNameGraphics`):

- `ShowNameLabel` measures `TextWidth(text)` with face 1/size 8, sets height 20, clears element to 0 if elemental icons are off, then creates the hover label (`K/Gfx_global_sprites.cpp:1492-1512`).
- `PlayerNameGraphics` adds `7` px to label width if `element > 0` (`K/Gfx_playername.cpp:14-15`); surface width = `label_width + 8`, height = 20 (`K/Gfx_playername.cpp:26-35`). Text is drawn at `(1,0)` **capitalized** (`net_client->Capitalize(name)`) (`K/Gfx_playername.cpp:59`).
- Colours (`K/Gfx_playername.cpp:43-56`): white `0xFFFFFF` (255,255,255); Gray `0xB9B9B9` (185,185,185); Silver `0xE1E1E1` (225,225,225); LightBlue `0xE7B790` -> RGB (144,183,231); Violet `14327000` = `0xDA9CD8` -> RGB (216,156,218); Gold `0x5BC8FB` -> RGB (251,200,91); Cream `0xD2FAFA` -> RGB (250,250,210).
- Element icon: if `0 < element < 7`, blit `element_icons` rect `GetElementIconRect(element)` at `(name_width+4, 2)` (`K/Gfx_playername.cpp:67-69`). `GetElementIconRect(e)` = `(8*e+120, 38, 8*e+127, 47)` on gfx002 resource 170 (`K/Gfx_interface.cpp:525-533`, `K/Gfxprotection.h:78`, `K/Gfxprotection.cpp:654`).
- Player hover position (`K/Sys_player.cpp:338-347`):
  ```
  x = 32*px - 32*py + scroll_x + 306 - (hover_label.text_width - 4)/2
  y = 16*px + 16*py + scroll_y + 90 - hover_label.text_height - 2*gender
  if shaking: x += shake_offset
  apply Player::GetAnimatedPosition(x,y)
  ```
  `hover_label.text_width` is the `label_width` after the optional +7, so it includes the element width in centring (`K/Gfx_playername.cpp:14-16`, `K/Sys_player.cpp:338-347`).
- Player hover label content: `name` plus a guild tag when present (three-letter tag ending in space shows two letters; `K/Sys_players.cpp:376-391`); colour style is 0 white, 1 ignored, 6 friend (`K/Sys_players.cpp:371-391`). Hidden players show labels only to self or admins above `HIDDEN_VIEW_ADMIN_LEVEL = 3` (`K/Gfx_global_sprites.h:14`, `K/Gfx_global_sprites.cpp:1362-1363`).

**NPC hover label**:

- `ShowNameLabel(npc_name->name, LabelColor_White, npc_name->element)` is called when the NPC under the mouse has no label (`K/Sys_npcs.cpp:519-520`), so it uses the same capitalized `PlayerNameGraphics` label, white colour, with the NPC's element icon.
- Position (`K/Gfx_global_sprites.cpp:1392-1404`):
  ```
  x = 32*nx - 32*ny + scroll_x + 306 - (hover_label.text_width - 4)/2
  y = 16*nx + 16*ny + scroll_y + 135 - hover_label.text_height
      - head_heights[g-1]
  if shaking: x += shake_offset
  ```
  Shown only when `label_shown && !walking && !attacking && !alt_attacking` and no health bar/damage is active (`K/Gfx_global_sprites.cpp:1388-1392`). Hover hit test uses `(32x-32y+scroll+319, 16x+16y+scroll+160)` and frame width/height (`K/Sys_npcs.cpp:509-516`).

**Player text label** (`RenderNameTag`):

- Surface 240 x 26, cleared to black; text drawn at `(1,0)` in face 1/size 8 **without capitalization** (`K/Gfx_player.cpp:175-200`).
- Text rect: `right = min(TextWidth(text)+4, 240)`, `bottom = min(TextHeight(text)+1, 26)` (`K/Gfx_player.cpp:200-205`).
- Colours (`K/Gfx_player.cpp:183-196`): white `0xFFFFFF`; Gray `0xB9B9B9`; Silver `0xE1E1E1`; LightBlue/Violet both `0x9CC8F5` -> RGB (245,200,156); Gold `0xA5F0FF` -> RGB (255,240,165); Cream `0xD2FAFA` -> RGB (250,250,210).
- Position (`K/Sys_player.cpp:352-364`): `x = 32x-32y+scroll_x+308 - (text_rect.right-4)/2`; `y = 16x+16y+scroll_y+84 - text_rect.bottom - 2*gender`; `x += shake_offset`; then `GetAnimatedPosition`.
- Blink: a blinking text label is drawn when `text_label_timer % 4 < 2` (`K/Gfx_global_sprites.cpp:1369-1373`); `Animate` decrements the timer each pass and triggers redraw at `%4 == 1` or `3` (`K/Sys_players.cpp:46-58`).

**Overlay visibility order** (`K/Gfx_global_sprites.cpp:1344-1428`): a player with any of `health_bar_start/health_bar_shown/damage_start/damage_shown` shows none of emote/balloon/label; otherwise priority is emote (if not walking/jumping/walking-start/jump-start, hidden restricted) > balloon > hover label > text label. NPCs likewise show no balloon/label while any health/damage state is active; priority balloon > hover label (label only when not walking/attacking/alt-attacking) (`K/Gfx_global_sprites.cpp:1382-1407`).

**Player overlays follow `Player::GetAnimatedPosition`** (`K/Sys_player.cpp:164-272`) while sprite blits use the rects in §2.4. Its adjustments: walking/jumping use the same Left/Up/Right/Down `8w/4w` formulas as the sprite (`K/Sys_player.cpp:169-199`); jump adds y lift `-14` for frames 0/2, `-22` for frame 1 (`K/Sys_player.cpp:200-204`); sitting chair adds y +14 (front/right) or +16 (left/up), floor adds y +19 (front/right) or y +21 and x ±3 (left/up) (`K/Sys_player.cpp:206-225`); attacking frames 1..3 apply lunge: ranged `x -= gender+2, y += gender` down / `x -= 3` left / `x += 3` up / `x += gender+2, y += gender` right (only frame !=3), melee `x-=7,y+=4` down, `x-=7-gender` left, `x+=7-gender` up, `x+=7,y+=4` right (`K/Sys_player.cpp:226-269`).

### 3.3 Health bars and damage numbers

All health-bar/damage sprites come from the **HUD sheet**, gfx002 resource `InterfaceBitmap_HudSheet = 158` (loaded with black transparent; `K/Gfxprotection.h:68`, `K/Gfxprotection.cpp:653`, `K/Gfx_interface.cpp:926-930`).

Rectangles on the HUD sheet (verified in `K/Gfx_interface.cpp`):

| Item | Rect | Citation |
|---|---|---|
| health-bar frame | `(0,28)-(40,35)` (40 x 7) | `K/Gfx_interface.cpp:211-214` |
| health-bar shadow | `(0,77)-(40,84)` (40 x 7) | `K/Gfx_interface.cpp:215-218` |
| health-bar fill `color`, length `L` | `(2, 7*color+37) - (L+2, 7*color+40)` (L x 3) | `K/Gfx_interface.cpp:351-358` |
| damage digit `style`, `digit` | `(9*digit+40, 12*style+28)-(+9,+10)` (9 x 10) | `K/Gfx_interface.cpp:325-335` |
| miss label `kind` | `(132, 12*kind+28)-(161, +10)` (29 x 10) | `K/Gfx_interface.cpp:338-348` |

`HealthBarFill` enum values: Green=0, Yellow=1, Red=2, Second=4, Third=5 (`K/Gfx_interface.h:4-11`). For `style/kind > 4`, damage/miss rects fall back to style 0 (`K/Gfx_interface.cpp:328-329,341-342`).

**Player health bar** (`K/Gfx_global_sprites.cpp:1534-1578`):

- Bar width stored in `health_bar_width` (or `second_bar_width`/`third_bar_width`) = `(int)(percent * 0.36)` (`K/Sys_players.cpp:2544-2562`; `HEALTH_BAR_SCALE=0.36`, `K/Sys_players.h:20`).
- Shadow drawn half-blended at `(x, y - 2*gender)` using shadow rect; frame at same point; fill at `(x+2, y+2 - 2*gender)` (`K/Gfx_global_sprites.cpp:1536-1574`).
- Kind 0 colour by width: `<=5` Red, `>5 && <=12` Yellow, else Green (`K/Gfx_global_sprites.cpp:1540-1560`). Kind 1 uses Second + `second_bar_width`; kind 2 uses Third + `third_bar_width` (`K/Gfx_global_sprites.cpp:1562-1574`).
- Caller points `(x,y)` passed to `DrawHealthBar` are `screen_x-18, screen_y-25` for attack/cast/stand/walk variants, `screen_x-18, screen_y-7` for floor sit, `screen_x-18, screen_y-12` for chair sit (`K/Gfx_global_sprites.cpp:625,706,813,937,1027,1093,1151`). Attack/walk/jump adjust bar origin first by the same `attack_direction/walk_direction/jump_direction` offsets as the actor (`K/Gfx_global_sprites.cpp:596-625,779-813,913-937`; jump bar lift is applied twice: `-28` on jump frames 0/2, `-44` on frame 1, `K/Gfx_global_sprites.cpp:803-813`).

**NPC health bar** (`K/Gfx_global_npcs.cpp:214-254`):

- `DrawHealthBar(label_x, label_y, style, level)` draws shadow half-blended at `(label_x-17, label_y-52)`, frame at same, fill at `(label_x-15, label_y-50)` (`K/Gfx_global_npcs.cpp:216-221`).
- Width comes from `health_bar_width` / `second_bar_width` / `third_bar_width` = `(int)(percent * 0.36)` (`K/Sys_npcs.cpp:749-768`). Style 0 colour: `level <=5` Red, `6..12` Yellow, `>12` Green; style 1 Second; style 2 Third (`K/Gfx_global_npcs.cpp:222-253`). `DrawNpc` passes the current bar's width as `level` (`K/Gfx_global_npcs.cpp:191-199`).
- `label_x/label_y` start at anchor and `anchor_y - head_height`, then receive the same attack/walk offsets as the sprite (but not base `frame_offsets`; see §1.2/§1.3) (`K/Gfx_global_npcs.cpp:33-34,58-81,113-150`).
- Damage number (`K/Gfx_global_npcs.cpp:256-275`): if `damage_amount <= 0 && !damage_heal`, miss rect at `(label_x-13, 2*damage_timer + label_y - 81)`; otherwise per digit `i=1..damage_digits`, digit rect at `(label_x - 4 - 8*damage_digits/2 + 8*i, 2*damage_timer + label_y - 82)` using style `damage_heal`. Timer is 8 passes from `ShowDamage` (`K/Sys_npcs.cpp:719-739`).

**Player damage numbers:** miss at `(x-13, 2*timer + y -52 -2*gender)`; digits at `(x -5 -8*digits/2 +8*i, same y)` (`K/Gfx_global_sprites.cpp:658-675,713-722,850-865,964-979,1031-1046,1097-1112,1155-1170`); timer 8 (`K/Sys_players.cpp:2508-2526`). Both bars and damage numbers use `BlitClipped`, so relative to the straight-blitted player anchor they gain `(9, 8)`; their `ClientTables` places are in §3.6.

### 3.4 Chat balloons (brief)

`Balloon(sender, text, style)` wraps and renders its own surfaces (`K/Gfx_balloon.cpp:10-17`):

- **Wrap:** `max_width = 150`; up to 6 lines (`lines[7]` array, `K/Gfx_balloon.h:15`); if `ShowBalloonName` and sender nonempty, the sender name is measured first and counted in width/height (`K/Gfx_balloon.cpp:37-55`). A line closes at a space when `TextWidth(piece) > max_width-50`, at `TextWidth(piece) > max_width` (with `-` appended), or end of text; trimmed lines update width/height (`K/Gfx_balloon.cpp:55-88`). Font is face 1, size 8; measured colour `0x080808` (`K/Gfx_balloon.cpp:47-49`).
- **Surfaces:** `bubble_rect = (0,0, text_width+16, text_height+13)`; fill and text surfaces that size, filled black (`K/Gfx_balloon.cpp:92-118`).
- **Render:** white filled rounded rect `(0,0)-(text_width+15,text_height+9)` with radius 10x10 and a 3-pixel tail (`K/Gfx_balloon.cpp:125-143`); text surface draws an outline and then text at x=7 starting y=5, line step 13 (`K/Gfx_balloon.cpp:150-209`). Sender name colour by style (`K/Gfx_balloon.cpp:183-200`): style 0 `0x214561`, 1 `0x101096`, 2 `0x109610`, 3 `0x961010`, 4 `0xAA0F78`, 5 `0x787E1E`, 6 `0x46F0FF`; body text colour `0x101010` (`K/Gfx_balloon.cpp:202-209`). Fill is white for every style in 0.3.29K (`K/Gfx_balloon.cpp:133-136`).
- **Draw:** fill surface alpha 160 then text surface opaque (`K/Gfx_balloon.cpp:221-225`).
- **Lifetime:** `balloon_timer = text.Length()/3 + 24`, decremented in Animate (`K/Sys_player.cpp:295-305`, `K/Sys_npc.cpp:150-164`); NPC queues up to 6 more while one shows (`K/Sys_npc.cpp:166-190`); player replaces the old one (`K/Sys_player.cpp:295-303`).
- **Positions:**
  - Player (`K/Sys_player.cpp:315-323`): `x = 32x-32y+scroll_x+302 - text_width/2`; `y = 16x+16y+scroll_y+76 - text_height - 2*gender`; `x += shake_offset`; then `GetAnimatedPosition` for both axes.
  - NPC (`K/Sys_npc.cpp:194-207`): `x = 32x-32y+scroll_x+302 - text_width/2`; `y = 16x+16y+scroll_y+112 - text_height - head_heights[g-1]`; `x += shake_offset`; then `GetAnimatedPosition` for both axes.

### 3.5 Actor emotes (brief)

Player emote faces are a 143x14 strip of 11 faces (`13*index`, 13x14) composed from gfx008 resource 108 face sheet crop `GetFaceStripRect(gender,skin)` (`K/Gfx_player.cpp:227-235`, `K/Gfx_global_sprites.cpp:250-258`, `K/Sys_players.cpp:1564-1572`). In 0.3.29K the face strip is overlaid with armour (offset 10,14-gender), hair top (8,14-gender), hat pixel-keyed (8,17-gender), or late hair (8,14-gender) drawn into a 13x14 emote buffer; the buffer is copied at 13*i for 11 faces (`K/Sys_players.cpp:1550-1572`). On-map emote bubbles are the interface emote sheet (gfx002 resource 138) frames 50x50 (`K/Gfx_interface.cpp:1057-1065`, `K/Gfxprotection.h:52`), drawn at alphas 170/150/130 depending on `emote_step` and at position `(32x-32y+scroll_x+306-22, 16x+16y+scroll_y+90-48)` plus `GetAnimatedPosition` (`K/Sys_player.cpp:275-292`). Emote face overlay on standing/sitting sprites is drawn only for front-facing directions (Down/Right) at `emote_rect` positions: stand `(scr_x+direction/3+2, scr_y+3-gender)-(x+15, y+17-gender)` (`K/Gfx_global_sprites.cpp:1135-1148`); chair `(same x, scr_y+17-gender)-(scr_y+31-gender)` (`K/Gfx_global_sprites.cpp:1076-1090`); floor `(same x, scr_y+22-gender)-(scr_y+36-gender)` (`K/Gfx_global_sprites.cpp:1009-1024`). The emote selection maps `emote_id` to `emote_first_frame`: 1->1, 3->5, 6->9, 5->13, 8->17, 4->21, 7->25, 2->29, 10->33, 9->37, 11->41, 12->45, 13->49, 14->53, 15->57; `emote_id==14` is changed to 11 earlier (`K/Sys_players.cpp:2618-2664`).

### 3.6 Fixed places and screen offsets in `ClientTables`

All `ClientTables` places are relative to the ground tile origin formula
`G = (32*x - 32*y + scroll_x + 278, 16*x + 16*y + scroll_y + 134)`, which is
also the tile anchor the renderer is given (`crates/eostudio-render/src/map/projection.rs:40-49`).
The original clients draw ground, items, effects and HUD through
`BlitClipped`/`BlitClippedAlpha`/`BlitClippedHalfBlend`, adding the view corner
`(9, 8)` to both the ground and those pictures, so their relative offsets are
unchanged. Pictures blitted straight to `OffscreenSurface` at full-screen
coordinates (players, and NPCs in 0.0.28) lose `(9, 8)` relative to the ground.
Overlays drawn with `BlitClipped` from the straight player anchor gain `(9, 8)`
relative to that anchor.

| Place | Function and source coordinates | Draw path | 0.3.x | 0.0.28 |
|---|---|---|---:|---:|
| `NpcAnchor` | `TMainForm.cpp:2084` `npc_x=...+309`, `npc_y=...+174` (`V/Gfx_npcs.cpp:66-67` `+319,+182`) | K clipped; V straight | (31, 40) | (32, 40) |
| `CharacterAnchor` | `DrawPlayer` `Gfx_global_sprites.cpp:464-465` (`V/Gfx_sprites.cpp:495-498`): `screen_x=...+310`, `screen_y=...+102` | straight | (23, -40) | (23, -40) |
| `EffectAnchor` | player/NPC/map effects `TMainForm.cpp:1768-1773,1889-1894,2012-2014,2115-2117,1669-1671`: `+309,+120` (same in V) | clipped | (31, -14) | (31, -14) |
| `ItemAnchor` | ground item `TMainForm.cpp:1679-1684`: `item_x=screen_x+32-w/2`, `item_y=screen_y+16-h/2` (same in V) | clipped | (32, 16) | (32, 16) |
| `SwingAnchor` | weapon effect `TMainForm.cpp:1852-1857` (`V/TMainForm.cpp:1342-1345`): `weapon_effect_x=...+267`, `weapon_effect_y=...+100` | clipped half-blend | (-11, -34) | (-11, -34) |
| `SwingDown` | same block, Down: `(0, 0)` | clipped half-blend | (0, 0) | (0, 0) |
| `SwingLeft` | same block, Left: `(-4, -15)` | clipped half-blend | (-4, -15) | (-4, -15) |
| `SwingUp` | same block, Up: `(+32, -15)` | clipped half-blend | (32, -15) | (32, -15) |
| `SwingRight` | same block, Right: `(+28, 0)` | clipped half-blend | (28, 0) | (28, 0) |
| `EmoteAnchor` | `Player::DrawEmote` `Sys_player.cpp:275-291`: `+306-22`, `+90-48` (same in V `Sys_player.cpp:292-310`) | clipped alpha | (6, -92) | (6, -92) |
| `NpcName` | `DrawNameLabel` `Gfx_global_sprites.cpp:1389-1404`: `...+306-(width-4)/2`, `...+135-height-head` (same in V `Gfx_sprites.cpp:1634-1642`) | clipped | (28, 1) | (28, 1) |
| `ItemName` | `DrawNameLabel` `Gfx_global_sprites.cpp:1410-1424`: `...+306-(width-4)/2`, `...+135-height` (same in V `Gfx_sprites.cpp:1650-1662`) | clipped | (28, 1) | (28, 1) |
| `PlayerName` | `Player::DrawHoverLabel` `Sys_player.cpp:338-346`: `...+306-(width-4)/2`, `...+90-height-2g` (same in V) | clipped | (28, -44) | (28, -44) |
| `PlayerText` | `Player::DrawTextLabel` `Sys_player.cpp:352-364`: `...+308-(right-4)/2`, `...+84-bottom-2g` (same in V) | clipped | (30, -50) | (30, -50) |
| `NpcBalloon` | `Npc::DrawBalloon` `Sys_npc.cpp:194-208`: `...+302-width/2`, `...+112-height-head` (same in V `Sys_npc.cpp:183-194`) | clipped alpha + clipped | (24, -22) | (24, -22) |
| `PlayerBalloon` | `Player::DrawBalloon` `Sys_player.cpp:315-326`: `...+302-width/2`, `...+76-height-2g` (same in V `Sys_player.cpp:316-326`) | clipped alpha + clipped | (24, -58) | (24, -58) |
| `NpcHealth` | K `Gfx_global_npcs.cpp:214-221` `label_x-17,label_y-52`; V `Gfx_npcs.cpp:385-408` `screen_x-26,screen_y-head-60` | clipped half-blend + clipped | (-17, -52) | (-17, -52) |
| `NpcHealthFill` | fill offset from the frame in the same functions: `(x+2, y+2)` | clipped | (2, 2) | (2, 2) |
| `PlayerHealth` | `DrawPlayer`/`DrawHealthBar` `Gfx_global_sprites.cpp:625,706,1151,1534-1578` (`V/Gfx_sprites.cpp:758,1345, etc.`): `screen_x-18, screen_y-25` | clipped, relative to player | (-9, -17) | (-9, -17) |
| `PlayerHealthFloor` | floor sit `Gfx_global_sprites.cpp:1027` (`V/Gfx_sprites.cpp:1164-1167`): `screen_x-18, screen_y-7` | clipped, relative to player | (-9, 1) | (-9, 1) |
| `PlayerHealthChair` | chair sit `Gfx_global_sprites.cpp:1093` (`V/Gfx_sprites.cpp:1258-1261`): `screen_x-18, screen_y-12` | clipped, relative to player | (-9, -4) | (-9, -4) |
| `PlayerHealthFill` | fill offset from the frame in `DrawHealthBar`: `(x+2, y+2)` | clipped | (2, 2) | (2, 2) |
| `NpcDamageMiss` | K `Gfx_global_npcs.cpp:256-261` `label_x-13, 2*timer+label_y-81`; V `Gfx_npcs.cpp:416,193` `screen_x-21, 2*timer+screen_y-head-87` | clipped | (-13, -81) | (-12, -79) |
| `NpcDamageDigits` | K `Gfx_global_npcs.cpp:262-275` `label_x-4-8*digits/2+8*i, ...-82`; V `Gfx_npcs.cpp:425,203` `screen_x-13-..., ...-87` | clipped | (-4, -82) | (-4, -79) |
| `PlayerDamageMiss` | `DrawPlayer` normal `Gfx_global_sprites.cpp:658-675`: `screen_x-13, 2*timer+screen_y-52-2g` (floor `-35`, chair `-39`; V same) | clipped, relative to player | (-4, -44) | (-4, -44) |
| `PlayerDamageDigits` | normal `screen_x-5-8*digits/2+8*i, ...-52-2g` (floor `-35`, chair `-39`) | clipped, relative to player | (4, -44) | (4, -44) |
| `PlayerDamageFloorMiss` | floor miss `Gfx_global_sprites.cpp:1031-1036` (`V/Gfx_sprites.cpp:1191-1194`): `screen_x-13, 2*timer+screen_y-35-2g` | clipped, relative to player | (-4, -27) | (-4, -27) |
| `PlayerDamageFloorDigits` | floor digits `Gfx_global_sprites.cpp:1038-1046` (`V/Gfx_sprites.cpp:1198-1207`): `screen_x-5-8*digits/2+8*i, ...-35-2g` | clipped, relative to player | (4, -27) | (4, -27) |
| `PlayerDamageChairMiss` | chair miss `Gfx_global_sprites.cpp:1097-1101` (`V/Gfx_sprites.cpp:1285-1288`): `screen_x-13, 2*timer+screen_y-39-2g` | clipped, relative to player | (-4, -31) | (-4, -31) |
| `PlayerDamageChairDigits` | chair digits `Gfx_global_sprites.cpp:1103-1112` (`V/Gfx_sprites.cpp:1292-1301`): `screen_x-5-8*digits/2+8*i, ...-39-2g` | clipped, relative to player | (4, -31) | (4, -31) |

For `PlayerHealth`/`PlayerDamage*` the renderer adds the place to the player's
screen anchor (tile origin plus `CharacterAnchor`). Player labels and balloons
above are already relative to the ground tile origin because their source
formula uses the `+306/+308/+302` constants against the same ground origin.

Character screen positions (`ClientTables::screen`) are offsets
from the straight-blitted player `screen_x/screen_y` anchor, so they do not
change with `CharacterAnchor`; `character_sprites` adds both. Both presets use
the same values (`K/Gfx_global_sprites.cpp:464-1175`; `V/Gfx_sprites.cpp:495-1335`):

| Action | Down | Left | Up | Right |
|---|---:|---:|---:|---:|
| Stand / attack 0 / cast | (-34, -18) | (-34, -18) | (-16, -18) | (-16, -18) |
| Melee attack 1-3 | (-40, -17) | (-40, -19) | (-10, -19) | (-10, -17) |
| Ranged attack 1-2 | (-40, -17) | (-38, -18) | (-12, -18) | (-10, -17) |
| Walk start | (-10, -31) | (-10, -7) | (-40, -7) | (-40, -31) |
| Walk step | (-8, 4) | (-8, -4) | (8, -4) | (8, 4) |
| Sit on floor | (-34, -5) | (-34, -2) | (-16, -2) | (-16, -5) |
| Sit on chair | (-34, -10) | (-34, -8) | (-16, -8) | (-16, -10) |

**Translucent paths:** `DrawTranslucentBuffer` clips the destination rect to
the view and calls `BlitClippedAlpha(clip.left - 9, clip.top - 8, ...)`; the
alpha blit adds `(9, 8)` back (`K/Gfx_global_sprites.cpp:1305-1339`;
`V/Gfx_sprites.cpp:1536-1570`; `V/Gfx_npcs.cpp:506-537`). Translucent players
and 0.0.28 NPCs therefore land on the same full-screen rect as their opaque
straight blits (and the clipped 0.3.x NPCs likewise keep `(31, 40)`); alpha
only changes blending.

---

## 4. Equipment icons in the paperdoll window (`Ctrl_paperdoll`)

**They use the same resource id as inventory icons** — there is no separate paperdoll icon formula.

- Slot setters store `*_graphic = ItemValues::GetGraphic(item_id) - 1`, i.e. the zero-based raw EIF `graphic` value minus one (`K/Ctrl_paperdoll.cpp:951-1054`). For example `head_graphic = GetGraphic(item_id)-1` (`K/Ctrl_paperdoll.cpp:954`).
- `DrawPaperdollWindow` passes that zero-based graphic index to `DrawSubItem(x,y,graphic)` (`K/Gfx_game.cpp:2078-2090,2118-2177`).
- `DrawSubItem` requests a `SubItemGraphic(graphic_id)`, whose loader reads gfx023 resource **`2 * graphic_id + 102`** (`K/Gfx_mapitems.cpp:118-124`, `K/Gfx_game.cpp:2080-2087`). With `graphic_id = raw_graphic - 1`, this is **`2*raw_graphic + 100`**, identical to `gfx_ids.rs::item_inventory_icon` (`crates/eostudio-core/src/gfx_ids.rs:50-59`).
- The inventory grid uses exactly the same path (`GetGraphic(item_id)-1` -> `RequestSubItemGraphic` -> `2*id+102`; `K/Gfx_interface.cpp:2474-2483`, `K/Gfx_mapitems.cpp:123`). Paperdoll background is gfx002 `InterfaceBitmap_PaperdollBackground = 149` (`K/Gfxprotection.h:59`, `K/Gfxprotection.cpp:658`); its 405x290 frame rows are at `top = 290*frame` (`K/Gfx_game.cpp:2860-2868`).
- Slot box positions and `GetPaperdollSlotOffset(item_size)` (centring based on EIF `size`) are in `K/Gfx_game.cpp:316-331,2118-2177`.

---

## 5. Differences between 0.0.28 (`client/game/`) and 0.3.29K

All entries below are verified in both source trees; visual-output equivalence claims are marked.

| Area | 0.0.28 (`V/`) | 0.3.29K (`K/`) |
|---|---|---|
| Source layout | combined `Gfx_npcs.cpp`/`Gfx_sprites.cpp`/`Gfx_npc.cpp` | split `Gfx_mapnpc(s).cpp`, `Gfx_global_npcs.cpp`, `Gfx_npc.cpp`, `Gfx_global_sprites.cpp`, `Gfx_player.cpp` (`K/Gfx_mapnpcs.cpp`, `K/Gfx_global_npcs.cpp`, `K/Gfx_npc.cpp`, `K/Gfx_global_sprites.cpp`) |
| NPC anchor | Full-screen `+319, +182`, blitted straight (`V/Gfx_npcs.cpp:66-67,452-503`), so `(+32, +40)` relative to the clipped ground tile (`319-9-278`, `182-8-134`) | Full-screen `+309, +174`, both ground and NPC clipped (`K/TMainForm.cpp:2084-2085`, `K/Gfx_global_npcs.cpp:203-210`), so `(+31, +40)` relative to the ground tile |
| Player anchor and clipped overlays | Full-screen `screen_x=...+310, screen_y=...+102` blitted straight like 0.3.29K (`V/Gfx_sprites.cpp:495-498`), so `(+23,-40)` relative to the clipped ground tile; labels, health and damage still blit through `BlitClipped`, gaining `(9,8)` relative to that anchor (`V/Sys_player.cpp:292-356`, `V/Gfx_sprites.cpp:1164-1207`) | Full-screen `+310,+102` blitted straight (`K/Gfx_global_sprites.cpp:464-465`), so `(+23,-40)` relative to the clipped ground tile; clipped overlays gain `(9,8)` relative to it (`K/Sys_player.cpp:275-364`, `K/Gfx_global_sprites.cpp:625,1031-1046,1097-1112,1154-1170`) |
| NPC frame offsets | index 10 = `(0,5)` (`V/Sys_npcs.cpp:42`); table identical otherwise (diff of assignment lists) | index 10 = `(-15,9)` after duplicate assignment (`K/Sys_npcs.cpp:36-44`); table otherwise identical up to index 169; 170..239 zero/default |
| NPC attack offset lookup | explicit `attack_frame_offsets[g-1]` (`V/Gfx_npcs.cpp:111-129`) | `frame_offsets[g + 239]` (`K/Gfx_global_npcs.cpp:60-80`), effective alias of `attack_frame_offsets[g-1]` given struct layout (inferred) |
| NPC idle counter type / wrap | `int idle_frame`, sets `-1` (`V/Sys_npc.h:15`, `V/Sys_npcs.cpp:339-345`); `255` vs `-1` does not exceed 1, so frame 1 is shown on 2 of 5 passes | `unsigned char idle_frame`, sets `255` (`K/Sys_npc.h:17`, `K/Sys_npcs.cpp:346-352`); `255 > 1`, so frame 1 is shown on 3 of 5 passes |
| NPC alpha | dying `30*countdown - 60` if countdown>2; wraith `random(20)+44`, attack 90; opaque `255`; `draw_alpha < 250` uses a 250x250 translucent buffer (`V/TMainForm.cpp:1560-1574`, `V/Gfx_npcs.cpp:10-30,48-60`) | dying `25*countdown` for `1<countdown<10` else 10; wraith `random(40)+24`, attack `'Z'=90`; default `-1` -> 255; direct alpha blit `alpha < 255` (`K/TMainForm.cpp:2086-2101`, `K/Gfx_global_npcs.cpp:203-211`) |
| NPC draw state/health positions | per-state health/damage blocks; standing bar uses `screen_x - 26`, `screen_y - head - 60`, which is `(-17,-52)` relative to the label point after `BlitClipped` adds `(9,8)` (`V/Gfx_npcs.cpp:155-157,385-408,416,425`); miss `(screen_x-21, -87)` -> `(-12,-79)`, digits `(screen_x-13..., -87)` -> `(-4,-79)`; alt attack draws no bar/damage (`V/Gfx_npcs.cpp:171-185`) | shared `label_x/label_y`, bar at `label_x-17,label_y-52`, miss `label_x-13,...-81`, digits `label_x-4...,...-82` (all clipped, so relative to the label point unchanged); alt attack sets `label_x=-1` and health test `label_x != 1` (`K/Gfx_global_npcs.cpp:189-199,216-221,256-275`); attack/walk label positions include base offsets per code |
| NPC frame 8 sheet allocation | `frame_count = 8`, writes frame slot 8 at `8*frame_width` (`V/Gfx_npc.cpp:45-67,82-145`) | same `frame_count = 8`, frame slot 8 load (`K/Gfx_npc.cpp:59-90`, `K/Gfx_mapnpcs.cpp:143-152`) — both have the same Open Question |
| Player body sheets | 72x406, 416x427, 192x406, 72x434, 96x364, 96x301, 100x406, face 143x196; 7 skin rows, **no skin clamp** (`V/Gfx_sprites.cpp:47-78,115-131,250-258`) | 72x696, 416x732, 192x696, 72x744, 96x624, 96x516, 100x696, face 143x336; 12 skin rows, clamp `skin>11 -> 11` (`K/Gfx_global_sprites.cpp:41-80,125-126,255`) |
| Kind skin sheet | `BodyBitmap_KindSheet = 109` exists in enum (`V/Gfxprotection.h:44`) but not loaded (`V/Gfxprotection.cpp:827-838`) or drawn (`V/Sys_players.cpp`, no kind references) | loaded (`K/Gfxprotection.cpp:923-937`) and drawn for skin 8, 9, 11 (`K/Sys_players.cpp:587-588`, kind tables in §2.3) |
| Player sit back-shield rear | Floor sit back `(18,6)` resource `S+2` (`V/Sys_players.cpp:877-879`) | Floor sit back `(21,6)` resource `S+1` (`K/Sys_players.cpp:807-809`) |
| Player ranged back-shield | front `(18,0)`; back `(18,0)` resource `S+3` (`V/Sys_players.cpp:1351-1354,1420-1423`) | front `(21,0)`; back `(21-item_shift,1)` resource `S+3` (`K/Sys_players.cpp:1350-1353,1417-1426`) |
| Player emote strip | copies face sheet crop only (`V/Sys_players.cpp:1514-1554`) | overlays armour/hair/hat into emote buffer before copying (`K/Sys_players.cpp:1550-1572`) |
| Hover label colours | LightBlue/Violet `0x9CC8F5`, Gold `0xA5F0FF` (`V/Gfx_playername.cpp:45-56`) | LightBlue `0xE7B790`, Violet `14327000` (`0xDA9CD8`), Gold `0x5BC8FB` (`K/Gfx_playername.cpp:49-54`) |
| Hover element icon | none; `PlayerNameGraphics` has no element parameter (`V/Gfx_playername.cpp:9,12`) | element parameter, +7 width, element icon blit (`K/Gfx_playername.cpp:12-16,67-69`), NPC hover passes `element` (`K/Sys_npcs.cpp:519-520` vs `V/Sys_npcs.cpp:523`) |
| Player text label colours | same as 0.3.29K (`V/Gfx_player.cpp:314-331`) | `K/Gfx_player.cpp:189-196` |
| Balloon constructor/render | takes prewrapped `String *lines, width, height, tinted`; bubble height `text_height+12`; style 1 fill `0xAAC8DC`, otherwise white; fixed text y=5,18,... (`V/Gfx_balloon.cpp:12-120`) | takes `sender,text,style`; wraps itself max 150; sender-name line optional; bubble height `text_height+13`; white fill for all styles; sender colour by style 0..6; line step 13 (`K/Gfx_balloon.cpp:10-17,37-88,92-118,122-225`) |
| NPC balloon queue | 5 queued while showing (`V/Sys_npc.cpp:147-180`, `V/Sys_npc.h` arrays `[6][5]`) | 6 queued (`K/Sys_npc.cpp:150-190`) |
| Barber graphics | `Gfx_barber.cpp` only loads background (`V/Gfx_barber.cpp:1-34`); style/colour cycling 0..20/0..9 with preview player drawn at `+250,+50` (`V/Ctrl_barber.cpp:95-160`, `V/Gfx_game.cpp:819-845`) | full 16-style grid rendering with resource formula `40*style+4*color+101/102` (`K/Gfx_barber.cpp:78-150`), preview at `+350,+50` (`K/Gfx_game.cpp:906-913`), server-driven style count/page/price (`K/Ctrl_barber.cpp:30-64,159-172`) |
| Paperdoll window | default `window_x=133, window_y=13` (`V/Ctrl_paperdoll.cpp:14-15`); drag clamp x>=250 (`V/Ctrl_paperdoll.cpp:780-782`) | default `120,16` (`K/Ctrl_paperdoll.cpp:16-17`); drag clamp x>=223 (`K/Ctrl_paperdoll.cpp:778-779`); tooltips added (`K/Ctrl_paperdoll.cpp:41-44`) |
| Visual fill/transparency API | direct `LoadFromResourceID`/`resource_bitmap` (`V/Gfx_player.cpp:85-158`, `V/Gfx_npc.cpp:60-160`) | `GfxTransfers` wrapper (`K/Gfx_player.cpp:85-159`, `K/Gfx_npc.cpp:103-117`, `K/Gfxtransfers.cpp`) — same black/pixel-key semantics |

No difference was found in the core resource-id formulas for NPC `40*g+61` (`K/Gfx_mapnpcs.cpp:68`, `V/Sys_npcs.cpp:647`), player hair/boots/armor/hat/weapon/shield bases (`K/Sys_players.cpp:544-549`, `V/Sys_players.cpp:620-625`), body sheet crop formulas (`K/Gfx_global_sprites.cpp:115-274`, `V/Gfx_sprites.cpp:115-258`), or item icon `2*g+100` (`K/Gfx_mapitems.cpp:123`, `V/Gfx_mapitems.cpp:132`, `K/Ctrl_paperdoll.cpp:954`, `V/Ctrl_paperdoll.cpp:889`, `K/Gfx_interface.cpp:2474`, `V/Gfx_interface.cpp:2662`); the 0.3.29K differences are the additional kind sheet, expanded skin rows, specific sitting/ranged offsets, labels/balloons/barber/paperdoll UI noted above.

---

## 6. Worked example: female, facing down-right (Right), walking frame 2

Assumption stated explicitly: "down-right" means the client's `FacingDirection_Right = 3`, which is the front/Down sheet drawn horizontally mirrored. The normal walk state also sets `walk_direction = Right = 3`.

Inputs (all values are raw player fields; equipment values are the EIF `spec1` / doll graphic values):

- `gender = 0` (female), `skin = 0` (not kind skin)
- `hair_style = 1`, `hair_color = 2`
- `boots (spec1) = 2`, `armor (spec1) = 3`, `hat (spec1) = 4`, `weapon (spec1) = 5`, `shield (spec1) = 2`
- Tile `(tx,ty)`, scroll offsets `(scroll_x, scroll_y)`, `walk_frame = 2` (third walk frame, shown in slot `2+1 = 3`)
- `hat = 4` is neither `hair_over_hat` (7..15 + {32,33,48,50}) nor `hair_hidden` (16..21 + {...}) (`K/Sys_players.cpp:568-581`), so hair top is drawn before the hat and late hair is skipped.
- `shield = 2` is not in `back_shield` set, so normal hand shield is drawn, no back-width wings.
- `weapon = 5` is not in the ranged weapon list, but the walking frame is unaffected.

Base resources (`K/Sys_players.cpp:544-549`):

| Layer | Formula | Base |
|---|---|---:|
| hair `H` | `40*1 + 4*2 + 61` | 109 |
| boots `B` | `40*2 + 61` | 141 |
| armor `A` | `50*3 + 51` | 201 |
| hat `T` | `10*4 + 91` | 131 |
| weapon `W` | `100*5 + 1` | 501 |
| shield `S` | `50*2 + 51` | 151 |

Libraries for female (`gender=0`): hair `gfx010`, boots `gfx012`, armor `gfx014`, hat `gfx016`, weapon `gfx018`, shield `gfx020`, body `gfx008` (`K/Fileprotection.h:31-44`, `K/Sys_players.cpp:481-489`).

Walk tail block for slot `k=3` (`K/Sys_players.cpp:1008-1156`) produces these **front_sheet** layer draw calls in order. (Front_sheet is what `Right` uses; mirroring is applied only at the final map blit.)

| # | Target frame slot | Gfx file | Resource id | Source/crop | Pixel offset `(x,y)` | Transparent key | Layer order code |
|---:|---|---:|---:|---|---|---|---|
| 1 | `front_sheet` slot 3 | `gfx018` (FemaleWeapons) | `W+3+1 = 505` | whole res | `(0,0)` | black | `K/Sys_players.cpp:1024-1033` |
| 2 | `front_sheet` slot 3 | `gfx010` (FemaleHair) | `H = 109` | whole res | `(28,8)` | black | `K/Sys_players.cpp:1035-1044` |
| 3 | `front_sheet` slot 3 | `gfx008` (CharacterBodies) | `102` (WalkSheet) | crop `GetWalkFrameRect(0, Down=0, 0, step=2)` = `(52,0)-(78,61)` (26x61) | `(30,19)` | black | `K/Sys_players.cpp:1046-1048`; crop `K/Gfx_global_sprites.cpp:135-154` |
| 4 | `front_sheet` slot 3 | `gfx012` (FemaleBoots) | `B+3+1 = 145` | whole res | `(26,56)` | black | `K/Sys_players.cpp:1058-1070` |
| 5 | `front_sheet` slot 3 | `gfx014` (FemaleArmor) | `A+3+1 = 205` | whole res | `(26,7)` | black | `K/Sys_players.cpp:1071-1083` |
| 6 | `front_sheet` slot 3 | `gfx010` (FemaleHair) | `H+1 = 110` | whole res | `(28,8)` | black | `K/Sys_players.cpp:1084-1094` |
| 7 | `front_sheet` slot 3 | `gfx016` (FemaleHats) | `T = 131` | whole res | `(28,5)` | **pixel-key `(1,32)`** | `K/Sys_players.cpp:1095-1105`; pixel key `K/Gfx_player.cpp:131` |
| 8 | `front_sheet` slot 3 | `gfx020` (FemaleShields) | `S+3+1 = 155` | whole res | `(19,34)` | black | `K/Sys_players.cpp:1126-1136` |

No kind layers (`skin=0`), no back-worn shield front/rear, no late hair (`hat=4` not over-hat). The matching **back_sheet** build (not used by Right, but produced for the same slot) would be: weapon `509` (0,0), hair base `111` (28,8), body `gfx008:102` crop `(156,0)-(182,61)` at (30,19), boots `149` (26,56), armor `209` (26,7), hair top `112` (28,8), hat `133` (28,5) pixel-keyed, shield `159` (19,34) (`K/Sys_players.cpp:1030-1133`; back crop line `1052-1054`).

**Final map draw call** (the only draw call per actor on the map; `K/Gfx_global_sprites.cpp:464-477,871-912`):

- Source: this player's composited `front_sheet`, frame slot 3 rect `(68*3,0)-(68*3+68,84) = (204,0)-(272,84)`, transparent key black (`K/Gfx_player.cpp:216-224`, `K/Gfx_global_sprites.cpp:907-909`).
- Screen anchor:
  - `screen_x = 32*tx - 32*ty + scroll_x + 310 + shake_offset`
  - `screen_y = 16*tx + 16*ty + scroll_y + 102`
- Destination rect for `walk_frame=2`, `walk_direction=Right=3`, then `direction=Right>Left` adds +18 to x:
  - pre-shift: `left = 8*2 + screen_x - 58 = screen_x - 42`; `right = 8*2 + screen_x + 10 = screen_x + 26`; `top = 4*2 + screen_y - 31 = screen_y - 23`; `bottom = 4*2 + screen_y + 53 = screen_y + 61`.
  - after `+18` x: **`left = screen_x - 24`, `right = screen_x + 44`, `top = screen_y - 23`, `bottom = screen_y + 61`** (68x84).
- **Mirror flag: true** (`direction >= Up`; `blt_fx->FX = 2`, horizontal flip) and sheet is `front_sheet` because `direction` is Down or Right (`K/Gfx_global_sprites.cpp:468-477,907-912`). Apply the view clip `(9,8)-(629,308)` with left/right source clip amounts swapped for the mirror (`K/Gfx_global_sprites.cpp:1226-1300,1431-1488`).
- The actor is depth-sorted by `(y, x)` with other players, before NPCs at the same tile (`K/Sys_players.cpp:1663-1690`, `K/Sys_npcs.cpp:807-836`, `K/TMainForm.cpp:1738-1990`).

(If "down-right" were intended to mean `Down = 0` with `walk_direction = Right`, the same layer table applies, but the final mirror flag would be false, sheet still `front_sheet`, and the final rect would be the Right-walk rect without the +18 x shift; the client's normal walk sets direction and walk direction equal, `K/Sys_players.cpp:156-165`.)

---

## Open questions

1. **NPC frame slot 8 vs 8-frame allocation.** `NpcResource::CreateSheets` allocates 8 frames (`frame_count = 8`, `K/Gfx_npc.cpp:70,74-86`) and `GetFrameRect(8)` starts at `8 * frame_width`, while `K/Gfx_mapnpcs.cpp:143-155` loads frames 6,7,8 and `K/Gfx_global_npcs.cpp:103-110` draws `GetFrameRect(8)`. Is the intended sheet 9 frames wide (slots 0..8, with the 8th frame being the alt-attack), or is the out-of-bounds slot 8 supposed to draw nothing/fail? This affects how resource `R+16/R+17` should be surfaced in a previewer. Verified defect in the client source; intended visual result unverified.
2. **NPC attack offset indexing.** `K/Gfx_global_npcs.cpp:60-80` indexes `frame_offsets[g+239]` on `frame_offsets[240]` instead of `attack_frame_offsets[g-1]`. Given the contiguous struct layout this aliases `attack_frame_offsets[g-1]` (inferred), and 0.0.28 does it explicitly (`V/Gfx_npcs.cpp:111-129`). A reimplementation should use the attack table; confirm no other compiler/layout assumptions are expected.
3. **Alt-attack health/damage suppression.** 0.3.29K sets `label_x = -1` for alt attack (`K/Gfx_global_npcs.cpp:111`) but tests `label_x != 1` before drawing the health bar (`K/Gfx_global_npcs.cpp:191`), so health/damage draws are still issued with `-1`-relative x; 0.0.28 draws no health/damage in alt attack (`V/Gfx_npcs.cpp:171-185`). Is the intended behavior suppressed health/damage or the literal negative position?
4. **Player `extra_sheets_loaded` never set true.** `LoadPendingGraphics` waits for `extra_sheets_loaded` to clear `graphics_pending` (`K/Sys_players.cpp:1583-1588`), but no code in the 0.3.29K file sets it true (only initialized false at `K/Sys_players.cpp:535,1634`); `draw_progress` is also forced to 99 (`K/Gfx_global_sprites.cpp:451-455`). This appears to be dead/omitted sheet work; does it affect any intended animation?
5. **NPC tables only cover graphics 1..170.** The constructor initializes 240 entries to zero (`K/Sys_npcs.cpp:17-21`) but assigns only indices 0..169 (`K/Sys_npcs.cpp:22-319`), so graphics 171..240 have no idle animation, zero offsets and head height 0. Graphic 171 is used as `NpcGraphic_AncientWraith` for special alpha (`K/Tmainform.h:67-71`). Is that intentional for this data set, or are offsets/tables missing for 171..240?
6. **EIF field terminology.** The task refers to the item's "graphic value (the EIF field)" for paperdoll resources. In 0.3.29K the player packet's equipment graphics come from EIF `spec_value` (= EO Studio `spec1`, "doll graphic"), while EO Studio's `graphic_id` is the gfx023 icon/ground graphic (`K/Itemvalues.cpp:157,181,352-357`, `S/Packets.cpp:8486,8564,8642,8668,8694`, `P/items.toml:339-346`). Confirm the previewer should use `spec1` for actor equipment and `graphic_id` for icons (this specification assumes yes).
7. **Mirroring with `direction` vs `attack_direction`/`walk_direction`/`cast_direction`.** The top-level mirror flag is set from `player->direction` (`K/Gfx_global_sprites.cpp:468-477`) while the action rect/sheet selection uses the action direction (`walk_direction`, `attack_direction`, `cast_direction`). Normal state machines keep them equal, but a previewer exposing independent controls must choose which variable drives the mirror; this document preserves the literal split.

