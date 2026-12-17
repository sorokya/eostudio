# Map entity forms and Entity List — data model and UX plan

This document records what each map entity layer means to the servers and
clients, then the form/UI we present for it. Behaviour and labels come from the
map schema (`presets/*/maps.toml` roles, attributes, presentation hints); this
document is the design reference, not a source of hard-coded vanilla names.

Sources used below:

- Original server/client: `../eo-verity/server/src/game/` and
  `../eo-verity/client/game-0.3.29k/`
- EOSERV (etheos): `../etheos/src/` and `../etheos/config/`
- REOSERV: `../reoserv/src/`
- Encoding: `crates/eostudio-formats/src/emf.rs` and the EMF layout in
  `crates/eostudio-core/presets/0.3.x/maps.toml`

The canonical model keeps one record per EMF row. The UI never loses
information: every grouped editing operation writes back the same fields of the
same records, so export bytes are unchanged for an unedited record and an
edited chest/warp/etc. still encodes through the schema layout byte-for-byte.

## 1. NPC spawns (`role = "npc_spawn"`, EMF `spawns`)

### What the data does

A row is `(x, y, npc, spawn_type, time, amount)`.

- **Tile** is the spawn point. The server picks a spot up to 2 tiles around it
  when placing an NPC (`../eo-verity/server/src/game/Npccontrol.cpp:62-69`,
  `../etheos/src/npc.cpp:112-156`, `../reoserv/src/map/map/events/spawn_npcs.rs:107-160`).
- **`amount`** is how many copies of the NPC are created and spawned at that
  point (`../eo-verity/server/src/game/Mapcontrol.cpp:910-935`,
  `../etheos/src/map.cpp:620-648`,
  `../reoserv/src/map/map/events/spawn_npcs.rs:35-59`).
- **`spawn_type`** is the movement/activity class, shown in the schema enum as
  plain words (Very fast … Static). The original server maps it to `act_ticks`
  (`../eo-verity/server/src/game/Npc.cpp:10-28`); EOSERV has a speed table and
  clamps above 7 to Static (`../etheos/src/npc.cpp:47-71`); REOSERV stores
  `spawn_type` on the NPC and uses it for movement and direction
  (`../reoserv/src/map/map/events/spawn_npcs.rs:44,171-180`).
- **`time`** means different things by case:
  - For a **static** spawn (original type 7, EOSERV >= 7, REOSERV >= 6), the
    stored value is the facing direction (`spawn_time & 3` / `% 4`):
    `../eo-verity/server/src/game/Npccontrol.cpp:88-94`,
    `../etheos/src/npc.cpp:68-72`,
    `../reoserv/src/map/map/events/spawn_npcs.rs:171-180`. The schema case
    presents it as a 4-way Direction choice, not a time.
  - Otherwise it is the **respawn wait**:
    - Original server: real seconds since death, checked every 6th NPC step;
      after a respawn the next wait adds a random 0-19 s (`base_spawn_time +
      random(20)`) (`../eo-verity/server/src/game/Npc.cpp:36-40`,
      `../eo-verity/server/src/game/Npccontrol.cpp:52-80`).
    - EOSERV: real seconds scaled by the global `SpawnRate` (`../etheos/src/world.cpp:50-70,462`,
      `../etheos/config/rates.ini:31-33`).
    - REOSERV: real seconds decremented once per real second (`../reoserv/src/world/world/tick.rs:58-59`,
      `../reoserv/src/map/map/events/spawn_npcs.rs:74`).
    - Game client: reads and discards the row (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:198-207`).

### Form

- **NPC**: one record picker link showing the NPC's real standing-frame icon
  (thumbnail service, generic placeholder until ready). The name is clickable
  to open the NPC editor; the drop arrow opens the picker. Stack list entries
  use the same real graphic icon.
- **Behaviour**: plain-word enum drop-down (`Very fast` … `Static`), with short
  help explaining that Static stands at the spawn tile and uses Direction.
- **Respawn / Direction**: for a normal spawn a numeric spin with its schema
  unit (`s`) and the encoding/game range shown dim beside it; for a static
  spawn the matching schema case swaps it to a 4-way Direction choice.
- **Amount**: numeric spin with its schema range shown dim.
- Stack layer keeps a compact selection list (real icons, always-visible row
  highlight) with Add/Remove; the embedded help strip at the bottom follows the
  focused/hovered field and shows shortened one-sentence server differences.

## 2. Item spawns / chests (`role = "item_spawn"`, EMF `items` / `chests`)

### What the data does

One EMF row is a chest **candidate**: `(x, y, key, chest_slot, item, time,
amount)`. Rows sharing `(x, y)` are one chest; rows sharing `chest_slot` within
that chest are alternative refills for that slot. The game client only reads
`x/y/key` and uses `key` for lock interaction; the server sends chest contents
in packets (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:219-229`).

- **Key** is one chest lock, not a per-item lock:
  - Original server writes the row's key into the chest on every row
    (`chest_iter->key_id = key_id`) and keys the chest with a Key item whose
    type is Key and whose `spec1` matches (`../eo-verity/server/src/game/Mapcontrol.cpp:696-708`,
    `../eo-verity/server/src/game/Players.cpp:436-445`).
  - EOSERV keeps the first non-zero key row (`chest->key = key > 0 ? key :
    chest->key`) (`../etheos/src/map.cpp:699`) and checks Key items by item type
    and key number (`../etheos/src/map.cpp:1863-1905` for doors; chests use
    `world->eif->GetKey(keynum)`).
  - REOSERV keeps the first non-zero key row (`if chest.key.is_none() && item.key != 0`)
    and checks the Key item's `spec1` (`../reoserv/src/map/map/utils/create_chests.rs:27-29,59-62`,
    `../reoserv/src/map/map/chest/open_chest.rs:34-49`).
  - Therefore the form has **one Key picker for the whole chest** and writes
    that value into every candidate record of the chest, which all three
    servers treat as one lock. Key 0 / `(none)` opens for anyone.
- **Slots** (`chest_slot` is 0-based in EMF):
  - Original server: each slot is one vector element; the first row of a slot
    creates it and up to three more rows become its alternatives
    (`alt_item_id1..3`); the original's add-item handler rejects once
    `slot_count > 4`, and the client chest window draws up to 5 entries
    (`../eo-verity/server/src/game/Mapcontrol.cpp:696-740,1268-1285`,
    `../eo-verity/server/src/game/Packets.cpp:3328-3334`,
    `../eo-verity/client/game-0.3.29k/Gfx_game.cpp:803-822`).
  - EOSERV converts `slot` to 1-based (`slot+1`) and defaults `ChestSlots = 5`
    (`../etheos/config/extra.ini:183-185`, `../etheos/src/map.cpp:668-702`);
    its add-item capacity check uses that setting.
  - REOSERV converts `chest_slot + 1` and rejects authored rows above
    `SETTINGS.chest.slots` (default 5, `../reoserv/src/map/map/utils/create_chests.rs:32-46`,
    `../reoserv/src/settings.rs:1090-1098`). The authored EMF byte `0..=4`
    therefore means slots 1..5 in the UI.
- **Refill time**:
  - Original server: time is in chest periods. `ChestController::Tick`
    decrements the slot countdown and refills when it reaches 0; one period is
    5000 main-timer firings (78.125 real seconds on the original's Windows
    timer) (`../eo-verity/server/src/game/Chestcontrol.cpp:32-53`,
    `../eo-verity/docs/server/SEMANTICS.md` S-TIMER; layout help in
    `presets/0.3.x/maps.toml`).
  - EOSERV: `time * 60` seconds, i.e. real minutes, checked once per second
    (`../etheos/src/map.cpp:51-110,692-694`).
  - REOSERV: real minutes compared with `Duration::try_minutes(spawn_time)`,
    checked every `chest_spawn_rate` ticks (`../reoserv/src/map/map/events/spawn_items.rs:33-36`,
    `../reoserv/src/world/world/tick.rs:76-78`).
  - Game client ignores it (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:219-228`).
- **Random pick on refill**:
  - Original server picks uniformly at random one of the slot's up-to-four
    alternatives when the slot refills; the slot's respawn delay comes from the
    first row that created the slot (`../eo-verity/server/src/game/Chestcontrol.cpp:53-81`,
    `../eo-verity/server/src/game/Mapcontrol.cpp:708-737`).
  - EOSERV collects all due spawn rows in the slot that are not currently in
    the chest and picks one at random; each row carries its own time
    (`../etheos/src/map.cpp:51-110`).
  - REOSERV collects rows of the slot whose elapsed time reached their own
    `spawn_time` and picks one at random (`../reoserv/src/map/map/events/spawn_items.rs:23-50`).
  - The form states this briefly: "When a slot refills, the server picks one of
    its items at random." with a short note that the original allows up to four
    alternatives per slot while EOSERV/REOSERV pick among due rows.

### Form

The item-spawn layer is presented as **one chest** stamp:

1. **Key** row: one key-item picker for the entire chest. It shows the key
   item's real inventory icon + name, is clickable to open that item's editor,
   and has a drop arrow for the filtered Key-item picker. Choosing a key writes
   that same value to every candidate record (all slots) without touching any
   other field.
2. **Slots (max 5)** heading with a short static line explaining the random
   refill pick and server time units.
3. Each used slot (`Slot 1` … `Slot 5`, stored 0-based in EMF) is a small
   section. Each candidate in the slot shows:
   - item picker link with the item's real inventory icon + name (clickable to
     open the item editor, drop arrow to pick; no raw ids),
   - Amount spin with schema range label,
   - Refill time spin with its schema unit (`periods` for the original; help
     notes EOSERV/REOSERV use minutes) and schema range label,
   - Remove button (`x`) for that candidate.
   An `+ Add item` action adds an alternative candidate to the slot (the
   original server reads up to 4 candidates per slot; extra rows are kept
   losslessly for EOSERV/REOSERV); `+ Add slot` adds a candidate in the first
   unused slot while used slots < 5 (the server slot limit comes from the
   schema presentation hint `widget = "slot:5"`, default 5). Empty slots are
   not drawn, so a one-slot chest stays compact.
4. Every candidate still maps 1:1 to an existing per-item record; edits write
   only the touched fields, so EMF encoding and byte-identical round trips are
   preserved.

## 3. Warps (`role = "warp"`, EMF `warps`)

### What the data does

A warp row is a source tile `(x, y)`, destination `(map, x, y)`, a minimum
character level, and a door/key value.

- Walking onto the source tile (or idling on it) warps the player to the
  destination tile on the destination map if the character's level is at least
  `level_required` (`../eo-verity/server/src/game/Mapcontrol.cpp:145-220`,
  `../etheos/src/map.cpp:979-1000`,
  `../reoserv/src/map/map/character/walk.rs:181-216`). The client shows a
  minimap marker and checks the level requirement too
  (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:280-305`).
- `level_required = 0` means no gate; the layout stores one char (0-252).
- `door` encoding is shared by server/client:
  - `0` = open warp tile,
  - `1` = passable door with no key (client AddDoor key 0),
  - `>= 2` = locked door requiring the Key item whose `spec1` equals this value.
  Original server: `Mapcontrol.cpp:1028-1042` loads lock_key, marks
  passable door and stores key when >1; `Packets.cpp:8391-8399` auto-warp logic;
  client `Mapprotection.cpp:286-305`. EOSERV/REOSERV use a warp spec/door field
  with 1 meaning a door and >1 a keyed door (`../etheos/src/map.cpp:583-606,1863-1932`,
  `../reoserv/src/map/map/character/walk.rs:157-192`,
  `../reoserv/src/map/map/character/open_door.rs:30-64`).

### Form

- Source `x`/`y` are the paint position and are not shown as raw map
  coordinates in the stamp.
- **Destination** group: Map link with table icon (click opens the destination
  map document, drop opens the map picker), a **Pick on map…** button that
  opens the modal map coordinate picker, and Destination X / Y numeric spins
  with schema range labels. Destination names and coordinates are shown, no raw
  ids.
- **Level required** numeric spin with schema range label and short help.
- **Door** checkbox plus **Key** key-item picker (same widget as the chest key:
  real item icon + name, click opens item editor, drop opens the filtered Key
  item picker). Checking Door with no key encodes keyless door `1`; choosing a
  key turns Door on and writes its key number; unchecking writes open warp `0`.
- Embedded help strip follows focused/hovered controls; key/reference links
  show real/tables icons async.

## 4. Signs (`role = "sign"`, EMF `signs`)

### What the data does

A sign record stores tile `(x, y)` and one `string_data` plus `title_length`
(the EMF string layout uses the first decoded byte as title length; see
`crates/eostudio-formats/src/emf.rs` and
`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:435-450`). The game client
click hit-tests signs on the tile and opens a message box with the title and
message split at `title_length` (`../eo-verity/client/game-0.3.29k/Sys_mouse.cpp:3253-3275`).
Servers do not act on signs (EOSERV/REOSERV skip them; original server's map
loader has no sign gameplay branch). The sign title/message text and exact
`string_data`/`title_length` bytes are kept losslessly.

### Form

- **Title** single-line edit and **Message** multiline memo, matching the
  existing split at the stored title length (`sign_text` helper): editing
  either rebuilds `string_data` and updates `title_length` from the title's
  character count, so re-encoding keeps the same split.
- Embedded help strip shows short help for Title/Message on focus; no raw
  layout fields are exposed.

## 5. Legacy door keys (`role = "door_key"`, EMF `doors`)

### What the data does

A legacy door key row is `(x, y, key)`. It is separate from warps and tile
specs.

- Original server stores the rows in `legacy_door_key_list`
  (`../eo-verity/server/src/game/Mapcontrol.cpp:657-675,948-957,1287-1304`).
  Key `0` means no key. On a door-open request the server reads the door key at
  the tile and requires a Key item with matching `spec1` when >0
  (`../eo-verity/server/src/game/Packets.cpp:2512-2525`); the client reads the
  same row and calls `AddDoor(x, y, key)`
  (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:208-218`). A keyed warp
  can also add a legacy door key entry for the warp tile on load
  (`../eo-verity/server/src/game/Mapcontrol.cpp:1036-1042`).
- EOSERV skips the door-key section when loading an EMF (`../etheos/src/map.cpp:579-585,650-655`);
  its doors are warp spec doors. REOSERV also models doors only from warp rows
  (`../reoserv/src/map/map.rs:105-118`), so legacy door keys are an
  original-server/client feature retained for lossless import/export.

### Form

- **Key** key-item picker with the same real item icon + name, click-to-open
  item editor and drop-arrow filtered Key picker. Changing it writes the key
  number (`spec1`) or 0 for `(none)` into the selected record; help notes the
  original server/client use this and that EOSERV/REOSERV ignore legacy door
  keys. The tile position is the painted position.

## 6. Entity List and cross-cutting UI polish

- **Entity List** rows and stack members carry the real record icon for their
  referenced record (item inventory icon / NPC standing frame, via the shared
  thumbnail service with generic table-icon placeholders while loading). Icons
  update asynchronously when `ThumbReady` arrives. Selecting a row keeps its
  highlight visible even when focus moves to the map viewport; a map refresh
  preserves the selected row when its key still exists.
- **Stack lists and layer switching**: list rows use full-row selection with
  the selection highlight always visible, so selecting an entry or switching
  between NPC Spawns and Item Spawns never drops the highlight. Layer-list
  active highlight stays driven by the active layer.
- **Embedded help strip**: every entity form has a bottom help strip (like the
  record editor description strip) showing the focused/hovered control's
  field name and short help; default text explains the layer's main operation
  (including the chest random-pick note). Schema help strings are shortened to
  one sentence per server where they describe timing differences, with full
  detail remaining in `docs/fields.md`; tooltips stay available but are short.
- **Ranges**: every numeric entity spin shows the schema's compact game range
  beside it in dim text (reusing the record editor's range helper).
