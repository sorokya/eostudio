# Field reference

This reference explains every field in EO Studio's default **0.3.x** preset
(`crates/eostudio-core/presets/0.3.x/*.toml`) and in project maps. It says what
each field does in the original Endless Online server and in the 0.3.29K client,
with units, common values, interactions, and an explicit note where a field is
unused or reserved. The type names, bounds, enum values, defaults and labels in
the tables come from the preset schema files; the editor help strings in those
files are a short designer-facing summary of this document, without source
citations (those live in the TOML comments and below). Fields and sections use
the schema `applies`/`cases`/`groups` extension described in `docs/schema.md`
to enable only the settings that matter for the selected item or NPC type;
every numeric field's bounds are the game's range where the game defines a
narrower one (clamped to the encoding capacity), and the encoding capacity
otherwise; every string's maximum length is the capacity of its smallest
layout encoding.

Combat fields are described briefly here. The hit-chance, damage, armor,
element, critical, experience, level, HP/TP/SP, weight and class stat-group
formulas live in `docs/combat.md`.

## Citation key

Every statement below is tied to `file:line`. The prefix identifies the source
tree:

| Prefix | Source |
|---|---|
| `S/` | [`eo-verity/server/src/game/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/server/src/game) — the original Endless Online server |
| `K/` | [`eo-verity/client/game-0.3.29k/`](https://github.com/ExileStudios/eo-verity/tree/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k) — the 0.3.29K client |
| `P/` | `crates/eostudio-core/presets/0.3.x/` — the default preset |
| full path | a file in this repository, e.g. `docs/rendering/map.md:700` |

For example, `S/Npcvalues.cpp:256-287` is
[`eo-verity/server/src/game/Npcvalues.cpp:256-287`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/server/src/game/Npcvalues.cpp#L256-L287).

## Time-valued fields and units

Timed fields keep their stored numbers unchanged for byte-identical round trips, so
the schema `unit` label names what the stored number means in the original
server's terms, in a short form, and the field help explains each server's
interpretation in real time:

- **`s`** — real seconds (for example NPC respawn time). The original server
  measures respawn with the wall clock (`Now()`), not with its game timer.
- **`periods`** — original-server chest periods, one per 5000 main timer
  firings. The original code requested a 10 ms timer (50 s per period), but on
  its Windows hosts the timer actually ticked every 15.625 ms (64 Hz), so one
  stored period is **78.125 real seconds**; 10 periods are about 13 minutes.
- **`units`** — formula units whose real duration is derived differently by each
  server or the client (spell cast time, Alcohol drunk time, reserved target
  time). The help gives each server's multiplier.

The original server's timer fired every 15.625 ms in practice, so its own
"second" of 100 timer periods is 1.5625 real seconds ([`eo-verity/docs/server/CONFIG.md`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/docs/server/CONFIG.md)
`tick_ms`, [`eo-verity/docs/server/SEMANTICS.md`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/docs/server/SEMANTICS.md) S-TIMER). Not every timed
field counts those seconds: NPC respawn is wall-clock seconds, cast time is
based on the client's hundredths-of-a-second clock, and client drunk/cast
animation runs from the client's 120 ms controller tick. The app shows the
stored value with its schema unit label (`60 s`, `10 periods`) in Entity List
captions, tooltips and record diffs, rather than inventing a converted real
time, because one conversion cannot represent EOSERV and REOSERV (which read
chest time as real minutes and differ on cast-time multipliers).

## Identifiers, records and attached lists

- `items`, `npcs`, `spells` and `classes` are positional: the record's id is
  its 1-based position in the file (`docs/project.md:159-162`). The server
  constructs each record with `GetCount() + 1` and looks it up by index
  (`S/Itemvalues.cpp:80-83`, `S/Npcvalues.cpp:81-84`,
  `S/Skillvalues.cpp:74-79`, `S/Classvalues.cpp:77-80`).
- `shops`, `skill_masters` and `inns` carry their own `behavior_id` with the
  schema `id` role; that id is not stored in record TOML but is kept in
  `ids.lock.toml` and filled on export (`docs/project.md:144-157`,
  `docs/schema.md`). Many server lookups use the behaviour id as a
  1-based list index too, so keep those ids sequential.
- `drops` and `talk` are attached to `npcs` by `npc_id` (`P/drops.toml`,
  `P/talk.toml`). The server loads them from separate files and attaches
  each row to the NPC with that id (`S/Npcvalues.cpp:138-145`,
  `S/Npcvalues.cpp:186-193`, `S/Npcvalues.cpp:207-216`).
- Integer widths follow EO encoding: `char` 0-252, `short` 0-64008, `three`
  0-16194276, `int` 0-4097152080 (`docs/schema.md`). The preset ranges are
  the game ranges from the table below where one is narrower than the
  encoding, and the capacity limits otherwise.
- Vanilla and Deep layouts share the same schema fields; fields missing from a
  layout are losses on export. The preset layout notes for Deep shops, skill
  masters, drops, inns and talk are summarised in `docs/schema.md`.

---

## Game ranges narrower than the encoding

Preset field bounds are the game's real minimum and maximum wherever the game
defines or assumes a narrower range, clamped to the smallest layout encoding's
capacity. Values outside the game range still import, export byte-identically
and load; validation reports them as a warning (`value-out-of-range`).
Every other integer field uses the full encoding capacity.

| Table | Field | Range | Reason |
|---|---|---|---|
| `classes` | `stat_group` | 0-4 | Groups 0-3 select a combat conversion; group 4 (Peasant) adds no group-derived stats (`S/Packets.cpp:8430-8462`, [`etheos/data/formulas.ini:38-66`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/formulas.ini#L38-L66)). |
| `drops` | `drops.rate` | 0-64000 | Drop chance is one roll out of 64000 (`S/Npcvalues.cpp:256-286`). |
| `inns` | `spawn_x`, `spawn_y`, `sleep_x`, `sleep_y`, `alternate_spawn_x`, `alternate_spawn_y` | 0-249 | Tile coordinates in the client's 250×250 map arrays (`K/Mapprotection.h:54-70`, `K/Mapprotection.cpp:184-188`). |
| `items` | `spec2`, `spec3` (Teleport case only) | 0-249 | Teleport scroll X/Y tile coordinates in the client's 250×250 map arrays (`K/Mapprotection.h:54-70`, `K/Mapprotection.cpp:184-188`); `spec2` also holds armor gender 0/1. |
| `items` | `element_damage` | 0-100 | Element power is capped at 100 in the element score calculation (`S/Gamecontrol.cpp:108-114`). |
| `items` | `level_requirement` | 0-253 | Character level cap 253: the experience table overflows past level 253 (`S/Gamecontrol.cpp:18-24`). |
| `npcs` | `element_weakness_damage` | 0-100 | Element power is capped at 100 in the element score calculation (`S/Gamecontrol.cpp:108-114`). |
| `shops` | `trades.max_amount` | 0-100 | The server bans a player who buys or sells more than 100 at once (`S/Packets.cpp:3502-3507`, `3546-3551`). |
| `spells` | `element_power` | 0-100 | Element power is capped at 100 in the element score calculation (`S/Gamecontrol.cpp:108-114`). |
| `spells` | `max_skill_level` | 0-253 | Character level cap 253: the experience table overflows past level 253 (`S/Gamecontrol.cpp:18-24`). |
| `talk` | `rate` | 0-100 | Talk chance is a percentage; the server rolls `random(100)` and compares the rate (`S/Npcvalues.cpp:231-249`, [`eo-protocol/xml/pub/server/protocol.xml:204-207`](https://github.com/Cirras/eo-protocol/blob/7fe75e651e11ef04ff5b6aca37c34c8d5517e9eb/xml/pub/server/protocol.xml#L204-L207)). |

Char-encoded level fields (`npcs.level`, `shops.min_level`, `shops.max_level`,
`skill_masters.min_level`, `skill_masters.max_level`,
`skill_masters.skills.level_requirement` and `inns.alternate_spawn_level`) are
clamped by the char encoding to 252 even though the level cap is 253, so their
bounds equal the encoding capacity.

---

## File header items

Preset layouts can put four layout-only items after the file magic:
`checksum_1` (`role = "checksum"`, `short`), `checksum_2`
(`role = "checksum"`, `short`), `record_count` (`role = "record_count"`,
`short`) and `version` (`role = "version"`, `char`)
(`P/items.toml`, `docs/schema.md`). They are not record
fields and are not editable in records: the two checksum values and version
byte live in `eostudio.toml` under `[files."<path>"]` (`checksums`, `version`):
they are reused for byte-identical round trips while the content hash matches,
new checksums are derived deterministically when content changes, the version
byte is carried, and the record count is computed from the records on export
(`docs/project.md:56-92`, `docs/schema.md`). The same header items are
present in both presets (`crates/eostudio-core/presets/0.0.28/items.toml`,
`crates/eostudio-core/presets/0.0.28/shops.toml`,
`docs/schema.md`).

- The vanilla EIF/ENF/ESF/ECF pub layouts (`items`, `npcs`, `spells`,
  `classes`) have all four items after the magic
  (`P/items.toml`, `P/npcs.toml`, `P/spells.toml`,
  `P/classes.toml`).
- The vanilla server layouts for `dts` shops, `dsm` skill masters, `dtd`
  drops, `din` inns and `ttd` talk have magic only, with no header items
  (`P/shops.toml`, `P/skill_masters.toml`,
  `P/drops.toml`, `P/inns.toml`, `P/talk.toml`).
- Their Deep layouts (`serv_shops.epf`, `serv_trainers.epf`,
  `serv_drops.epf`, `serv_inns.epf`, `serv_chats.epf`) have all four items
  after the magic (`P/shops.toml`, `P/skill_masters.toml`,
  `P/drops.toml`, `P/inns.toml`, `P/talk.toml`).

The server reads magic at bytes 1-3, then from part 1 only reads
`checksum_1` as `rid[0]` (bytes 4-5), `checksum_2` as `rid[1]` (bytes 6-7)
and `record_count` (bytes 8-9); it sets `total` and `num_records` to that
count and loads records across parts until it is reached
(`S/Itemvalues.cpp:65-79`, `S/Npcvalues.cpp:66-78`,
`S/Skillvalues.cpp:59-73`, `S/Classvalues.cpp:58-72`). The NPC loader does not
read the version byte; the item, spell and class loaders read byte 10 into an
unused local `version` (`S/Itemvalues.cpp:75`, `S/Skillvalues.cpp:69`,
`S/Classvalues.cpp:68`). The welcome file-check reply sends each table's
`rid[0]`, `rid[1]` and `num_records` as EO shorts (along with the current
map's checksums and size) (`S/Packets.cpp:1676-1697`), and the server serves a
requested pub part's raw bytes on request (`S/Packets.cpp:2161-2210`).

The 0.3.29K client's `ReadHeader` reads `checksum_high`, `checksum_low` and
`record_count` from part 1 of each file (`K/Itemvalues.cpp:33-71`,
`K/Npcvalues.cpp:37-75`, `K/Skillvalues.cpp:31-69`,
`K/Classvalues.cpp:29-68`). On the welcome reply it compares those three
values with the server's; if any differ (or the map checksum/size differ) it
marks the file as needed, deletes the local parts and clears the table so the
client requests the file again (`K/Packetproces.cpp:136-224`). The full
loaders read `checksum_high`, `checksum_low`, `record_count` and `version`
from every part header but take the expected record count from the first part
(`K/Itemvalues.cpp:128-145`, `K/Npcvalues.cpp:132-147`,
`K/Skillvalues.cpp:125-140`, `K/Classvalues.cpp:124-139`). Map headers use
the same two-short signature as `rid` at bytes 4-7, compared together with
the map file size when selecting or warping (`S/Mapcontrol.cpp:876-882`,
`S/Packets.cpp:1676-1685`, `K/Mapprotection.cpp:77-109`,
`K/Packetproces.cpp:145-155`; see also the map `rid` field above).

## Items (`items`, EIF)

An item record is one row of `pub/dat001.eif` and later parts. The client loads
name, graphic, type, stats, requirements and special fields from EIF and uses
them for inventory, equip checks, tooltips, icons and ground items
(`K/Itemvalues.cpp:150-200`). The server loads the same records but does not
keep the item name or graphic id; it uses the numeric fields for use, equip,
combat and weight behaviour (`S/Itemvalues.cpp:121-170`, `S/Itemvalue.h:44-88`).
Item id 1 is gold (`K/Itemvalue.h:4-8`, `S/Packets.cpp:3515-3517`).

### Item enums

- **ItemType** (`P/items.toml`; server subset `S/Itemvalue.h:16-39`;
  client names `K/Itemvalue.h:10-41`): 0 General, 1 Reserved1 (client calls it
  General), 2 Currency, 3 Heal, 4 Teleport, 5 client Transformation, 6
  ExpReward, 7 client SkillBook, 8 client VisualDocument, 9 Key, 10 Weapon, 11
  Shield, 12 Armor, 13 Hat, 14 Boots, 15 Gloves, 16 Accessory, 17 Belt, 18
  Necklace, 19 Ring, 20 Armlet, 21 Bracer, 22 Alcohol, 23 EffectPotion, 24
  HairDye, 25 CureCurse, 26-29 client Buff, Debuff, TitleCertificate and
  HairTool. The server's enum only names the types it acts on: 3, 4, 6, 9,
  10-25 (`S/Itemvalue.h:16-39`).
- **ItemSubtype** (`P/items.toml`): None 0, Ranged 1, Arrows 2, Wings 3,
  Reserved4 4.
- **ItemSpecial** (`P/items.toml`): Normal 0, Rare 1, Legendary 2, Unique
  3, Lore 4, Cursed 5.
- **Element** (`P/items.toml`): None 0, Light 1, Dark 2, Earth 3, Wind 4,
  Water 5, Fire 6.
- **ItemSize** (`P/items.toml`): Size1x1 0 through Size2x4 7.

### Item type rules

The item fields are type-aware. The fields shared by every item type are
`name`, `graphic_id`, `type`, `special`, `weight`, `size` and the reserved
hidden byte; `subtype` applies to Weapon and Shield, and the table below lists
the other fields enabled for each type family and the type-specific meanings
of `spec1`–`spec3`:

| Type family (ItemType) | Applicable special fields | `spec1` | `spec2` | `spec3` |
|---|---|---|---|---|
| All types | `name`, `graphic_id`, `type`, `special`, `weight`, `size`; `subtype` only Weapon/Shield | — | — | — |
| Weapon, Shield, Armor, Hat, Boots, Gloves, Accessory, Belt, Necklace, Ring, Armlet, Bracer | `hp`, `tp`, `min_damage`, `max_damage`, `accuracy`, `evade`, `armor`, `return_damage`, STR..CHA bonuses, the six resistances, `element`, `element_damage`, `class_requirement`, `str_requirement`..`cha_requirement`, `level_requirement`; `subtype` only Weapon/Shield | Doll/paperdoll graphic | Armor only: gender as choice (0 Female, 1 Male) | — |
| Heal | `hp`, `tp` | — | — | — |
| Teleport | `level_requirement`, `spec1`–`spec3` | Map (ref maps; 0 with X/Y 0 = home inn) | X tile | Y tile |
| ExpReward | `spec1` | Experience | — | — |
| EffectPotion | `spec1` | Effect graphic id (0–239) | — | — |
| HairDye | `spec1` | Hair colour | — | — |
| Alcohol | `spec1` | Drunk time (units; game client 1.2 s/unit + 12 s) | — | — |
| Key | `spec1` | Key number | — | — |
| Transformation (enum Reserved5) | `spec1` | Skin | — | — |
| SkillBook (enum Reserved7) | `spec1` | Spell (ref spells) | — | — |
| VisualDocument (enum Reserved8) | `spec1` | Document number | — | — |
| HairTool (enum Reserved29) | `spec1` | Hair style | — | — |
| General, Currency, Reserved1, CureCurse, Buff/Debuff, TitleCertificate and other reserved types | none of the type-specific fields | — | — | — |

The preset's `applies` conditions encode the enabled fields; `[[fields.cases]]`
override label, help, unit and reference per type (for example `spec1` is Map,
Doll graphic, Experience, and so on). Sources: `S/Itemvalues.cpp:202-336`,
`S/Packets.cpp:2606-2765`, `K/Ctrl_inventory.cpp:192-700`,
`K/Ctrl_tooltip.cpp:108-438`, `K/Packetproces.cpp:1130-1285`.

### Item fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `name` (Name) | string, max 252 bytes | Client shows it in inventory, tooltips, shops, ground labels, notifications and chat. Server passes it to `AddItem` but does not store or use it. | 1-30 characters; names may repeat because ids identify items. | `P/items.toml`; `S/Itemvalues.cpp:121-170`; `S/Itemvalue.h:44-88`; `K/Itemvalues.cpp:150-156`; `K/Ctrl_tooltip.cpp:107-131` |
| `graphic_id` (Graphic) | int 0-64008 | Client uses the raw id for gfx023: ground items at `2*id+99`, inventory/paperdoll icons at `2*id+100`. Server ignores it (not stored). | 1-240 typical; 0 draws nothing. Gold (item 1) overrides its ground icon by amount. | `P/items.toml`; `docs/rendering/effects.md:115-125`; `K/Gfx_mapitems.cpp:83`; `K/Gfx_mapitems.cpp:123`; `S/Itemvalues.cpp:121-170` |
| `type` (Type) | enum ItemType | Selects use/equip behaviour: Heal restores HP/TP; Teleport warps; CureCurse removes cursed gear; EffectPotion broadcasts an effect; HairDye changes colour; ExpReward adds experience; Key matches door/chest locks; equipment types 10-21 select slots; client also handles Transformation, SkillBook, VisualDocument, TitleCertificate, HairTool and Buff/Debuff display. The server only implements the branches in its enum. | Set to 0 or 1 for plain items, 2 for currency, 3 for potions, 10-21 for gear. | `P/items.toml`; `S/Itemvalue.h:16-39`; `S/Packets.cpp:2559-2772`; `K/Ctrl_inventory.cpp:192-320`; `K/Ctrl_tooltip.cpp:147-197` |
| `subtype` (Subtype) | enum ItemSubtype | Server: weapon subtype 1 (bow) requires subtype 2 arrows in the shield slot before attacking. Client: action gate uses subtype 1/2 for ranged/arrows; the drawn ranged frames come from a fixed list of weapon doll graphics, not subtype. | 0 for almost everything; 1 on bows, 2 on arrows, 3 on wings. | `P/items.toml`; `S/Packets.cpp:9143-9146`; `docs/rendering/actors.md:83` |
| `special` (Special) | enum ItemSpecial | Client colours the name/tooltip line by value (1-5) and labels cursed items. Server: Lore (4) blocks dropping, chest storage and trade offers; Cursed (5) blocks unequipping and is removed by a CureCurse item. Values 1-3 have no server rule. | 0 normal; 4 lore; 5 cursed. | `P/items.toml`; `S/Players.h:17-21`; `S/Packets.cpp:2785`; `S/Packets.cpp:3186-3187`; `S/Packets.cpp:3324`; `S/Packets.cpp:4162`; `S/Players.cpp:941`; `K/Ctrl_tooltip.cpp:136-140`; `K/Ctrl_tooltip.cpp:173-178`; `K/Sys_items.cpp:40-59` |
| `hp` (HP) | int 0-64008 | For Heal items, amount of HP restored on use. For equipment, max-HP bonus while worn. Client tooltip shows heal amount or `add+ Xhp`; notification shows `+hp` on heal use. | 0 none; potions 50-1000; gear bonuses commonly 5-200. | `P/items.toml`; `S/Packets.cpp:2678-2695`; `S/Packets.cpp:3120`; `K/Ctrl_tooltip.cpp:198-204`; `K/Ctrl_tooltip.cpp:269-276`; `K/Ctrl_notification.cpp:84-104`; `K/Packetproces.cpp:1145-1159` |
| `tp` (TP) | int 0-64008 | For Heal items, amount of TP restored on use. For equipment, max-TP bonus while worn. Client tooltip and notification show it similarly. | 0 none; typical 0-500. | `P/items.toml`; `S/Packets.cpp:2678-2695`; `S/Packets.cpp:3121`; `K/Ctrl_tooltip.cpp:198-204`; `K/Ctrl_tooltip.cpp:269-276` |
| `min_damage` (Minimum damage) | int 0-64008 | Added to the wearer's minimum physical damage while equipped; shown in item tooltip as part of `min-max`. Combat formulas are in `docs/combat.md`. | 0 for non-weapons; typical weapon 1-100. | `P/items.toml`; `S/Packets.cpp:3115`; `K/Ctrl_tooltip.cpp:233-251` |
| `max_damage` (Maximum damage) | int 0-64008 | Added to the wearer's maximum physical damage while equipped; tooltip shows `min-max`. Keep at least `min_damage`. | 0 for non-weapons; typical weapon 5-200. | `P/items.toml`; `S/Packets.cpp:3116`; `K/Ctrl_tooltip.cpp:233-251` |
| `accuracy` (Accuracy) | int 0-64008 | Added to accuracy while equipped; tooltip shows `Xhit`. Compared with target evade by the hit-rate formula. | 0-200 typical. | `P/items.toml`; `S/Packets.cpp:3117`; `K/Ctrl_tooltip.cpp:278-290` |
| `evade` (Evade) | int 0-64008 | Added to evasion while equipped; tooltip shows `Xeva`. | 0-200 typical. | `P/items.toml`; `S/Packets.cpp:3118`; `K/Ctrl_tooltip.cpp:280-294` |
| `armor` (Armor) | int 0-64008 | Added to armor while equipped; tooltip shows `Xar`. | 0-200 typical. | `P/items.toml`; `S/Packets.cpp:3119`; `K/Ctrl_tooltip.cpp:282-294` |
| `return_damage` (Return damage) | int 0-252 | Loaded by server and client; client shows `Xrd` and `r.dam+` in the extended tooltip only. Server never reads it in combat. Unused beyond tooltip. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:141`; `S/Itemvalue.h:59`; `K/Ctrl_tooltip.cpp:284-299` |
| `str` (STR bonus) | int 0-252 | Added to adjusted strength while equipped; client tooltip shows `Xs` in `stat+`. Server uses adjusted stats for combat and requirements. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3122`; `K/Ctrl_tooltip.cpp:301-306` |
| `intl` (INT bonus) | int 0-252 | Added to adjusted intelligence while equipped; tooltip shows `Xi`. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3124`; `K/Ctrl_tooltip.cpp:307-311` |
| `wis` (WIS bonus) | int 0-252 | Added to adjusted wisdom while equipped; tooltip shows `Xw`. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3123`; `K/Ctrl_tooltip.cpp:312-316` |
| `agi` (AGI bonus) | int 0-252 | Added to adjusted agility while equipped; tooltip shows `Xa`. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3125`; `K/Ctrl_tooltip.cpp:317-321` |
| `con` (CON bonus) | int 0-252 | Added to adjusted constitution while equipped; tooltip shows `Xc`. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3126`; `K/Ctrl_tooltip.cpp:322-326` |
| `cha` (CHA bonus) | int 0-252 | Added to adjusted charisma while equipped; tooltip shows `Xch`. | 0-50 typical. | `P/items.toml`; `S/Packets.cpp:3127`; `K/Ctrl_tooltip.cpp:327-333` |
| `light_resistance` (Light resistance) | int 0-252 | Loaded by both; client shows `Xl` in the extended tooltip (up to four nonzero resists shown) only. No combat use in the original server or client. | Keep 0 unless the tooltip line is wanted. | `P/items.toml`; `S/Itemvalues.cpp:148`; `K/Ctrl_tooltip.cpp:334-339` |
| `dark_resistance` (Dark resistance) | int 0-252 | Same as light resistance; tooltip shows `Xd`. Unused in combat. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:149`; `K/Ctrl_tooltip.cpp:340-344` |
| `earth_resistance` (Earth resistance) | int 0-252 | Same; tooltip shows `Xe`. Unused in combat. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:150`; `K/Ctrl_tooltip.cpp:345-349` |
| `air_resistance` (Air resistance) | int 0-252 | Same; tooltip shows `Xa`. Unused in combat. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:151`; `K/Ctrl_tooltip.cpp:350-354` |
| `water_resistance` (Water resistance) | int 0-252 | Same; tooltip shows `Xw`. Unused in combat. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:152`; `K/Ctrl_tooltip.cpp:355-359` |
| `fire_resistance` (Fire resistance) | int 0-252 | Same; tooltip shows `Xf`. Unused in combat. | Keep 0. | `P/items.toml`; `S/Itemvalues.cpp:153`; `K/Ctrl_tooltip.cpp:360-368` |
| `spec1` (Special value) | int 0-16194276 | Type-dependent value, shown with a per-type case. Server uses: equipment doll graphic (`GetSpecValueForTypes`), Teleport map, ExpReward experience, EffectPotion effect id, HairDye colour, Key number. Client also uses: VisualDocument id, HairTool hair style, Transformation skin, SkillBook spell id, Alcohol drunk time, and the tooltip transform preview. Other types disable the field. For Alcohol, `spec1` is drunk time in `units`: the original server sends the drink result without reading it (`S/Packets.cpp:2642-2651`); the 0.3.29K game client reads it and stays drunk for 10 ticks per unit plus 100 base ticks (`K/Packetproces.cpp:1230-1233`, `K/Ctrl_chat.cpp:1067-1071`), with its controller ticking every 20th 6 ms tick = 120 ms (`K/TMainForm.cpp:500,1345-1370`), so 1.2 real s per unit + 12 s. EOSERV consumes the drink with no drunk effect ([`etheos/src/handlers/Item.cpp:195-208`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/src/handlers/Item.cpp#L195-L208)); REOSERV sends Alcohol without a duration ([`reoserv/src/map/map/character/use_item.rs:156-158`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/character/use_item.rs#L156-L158)). | Use 0 unless the selected `type` documents a use; for wearables this is the doll/equipment graphic. | `P/items.toml`; `S/Itemvalues.cpp:202-267`; `S/Packets.cpp:2606-2660`; `S/Players.cpp:436-445`; `K/Ctrl_inventory.cpp:192-245`; `K/Ctrl_inventory.cpp:285-300`; `K/Packetproces.cpp:1225-1236`; `K/Ctrl_tooltip.cpp:113`; `K/Ctrl_tooltip.cpp:432-437`; `K/Packetproces.cpp:1230-1233`; `K/Ctrl_chat.cpp:187-198,1067-1071`; `K/TMainForm.cpp:500,1345-1370`; [`etheos/src/handlers/Item.cpp:195-208`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/src/handlers/Item.cpp#L195-L208); [`reoserv/src/map/map/character/use_item.rs:156-158`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/character/use_item.rs#L156-L158) |
| `spec2` (Special 2) | int 0-252 (0-249 for Teleport, per-case bounds) | Teleport scroll X coordinate (server; 0-249), or Armor gender 0 female / 1 male (server equip check and client equip check), shown as the choice Female/Male for Armor. 0.3.29K client names it `gender`. Only enabled for Teleport and Armor. | 0 or 1 for armour; 0-249 for scroll X. | `P/items.toml`; `S/Itemvalues.cpp:230-241`; `S/Itemvalues.cpp:269-279`; `S/Packets.cpp:2734-2735`; `K/Itemvalues.cpp:182`; `K/Ctrl_tooltip.cpp:166-171`; `K/Ctrl_inventory.cpp:424-445` |
| `spec3` (Special 3) | int 0-252 (0-249 for Teleport, per-case bounds) | Teleport scroll Y coordinate (server). Client loads it but does not use it directly. Only enabled for Teleport. | Set with `spec1` map and `spec2` X. | `P/items.toml`; `S/Itemvalues.cpp:230-241`; `S/Packets.cpp:2734-2735`; `K/Itemvalues.cpp:183` |
| `level_requirement` (Level requirement) | int 0-253 | Server rejects equipping and refuses to read a Teleport scroll when player level is lower. Client refuses equip and shows the level in the tooltip. Enabled for wearables and Teleport. Capped at the game level cap 253 (project `formulas.toml max_level` may lower it further). | 0 none; typical 1-200. | `P/items.toml`; `S/Packets.cpp:3094-3095`; `S/Packets.cpp:2726-2732`; `K/Ctrl_inventory.cpp:337-342`; `K/Ctrl_tooltip.cpp:376-382`; `docs/combat.md:§1.6` |
| `class_requirement` (Class requirement) | int 0-64008, ref classes | Server accepts the character's class or any descendant through `parent_type`; client checks the same inheritance. 0 means any class. Client tooltip shows the class name. | 0 any; otherwise a base class id. | `P/items.toml`; `S/Classvalues.cpp:119-131`; `S/Packets.cpp:3088-3093`; `K/Classvalues.cpp:235-246`; `K/Ctrl_inventory.cpp:325-335`; `K/Ctrl_tooltip.cpp:370-374` |
| `str_requirement` (STR requirement) | int 0-64008 | Minimum adjusted STR to equip. The editor, validation, tooltips and the 0.3.29K client all use this aligned field; the original server's one-byte-early misread (`S/Itemvalues.cpp:97-99`) is documented in `docs/schema.md` but never emulated. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3096-3097`; `K/Itemvalues.cpp:185-186`; `K/Ctrl_inventory.cpp:346-364`; `K/Ctrl_tooltip.cpp:386-400`; `docs/schema.md` |
| `int_requirement` (INT requirement) | int 0-64008 | Minimum adjusted INT to equip. Client tooltip and equip check show `Xi`; descendants do not change this check. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3098-3099`; `K/Ctrl_inventory.cpp:348-349`; `K/Ctrl_tooltip.cpp:391-395` |
| `wis_requirement` (WIS requirement) | int 0-64008 | Minimum adjusted WIS to equip. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3100-3101`; `K/Ctrl_inventory.cpp:350-351`; `K/Ctrl_tooltip.cpp:396-400` |
| `agi_requirement` (AGI requirement) | int 0-64008 | Minimum adjusted AGI to equip. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3102-3103`; `K/Ctrl_inventory.cpp:352-353`; `K/Ctrl_tooltip.cpp:401-405` |
| `con_requirement` (CON requirement) | int 0-64008 | Minimum adjusted CON to equip. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3104-3105`; `K/Ctrl_inventory.cpp:354-355`; `K/Ctrl_tooltip.cpp:406-410` |
| `cha_requirement` (CHA requirement) | int 0-64008 | Minimum adjusted CHA to equip. | 0 none; typical 0-200. | `P/items.toml`; `S/Packets.cpp:3106-3107`; `K/Ctrl_inventory.cpp:356-364`; `K/Ctrl_tooltip.cpp:411-430` |
| `element` (Element) | enum Element | Client shows the element icon and, for wearables, an elemental damage line. Server adds `element_damage` to the wearer's element pool for this element on equip (subtracts on unequip), and uses a weapon's element to choose the elemental attack type. | 0 none; 1-6 for element-themed gear. | `P/items.toml`; `S/Packets.cpp:3113-3114`; `S/Packets.cpp:3191-3192`; `S/Itemvalues.cpp:216-228`; `S/Packets.cpp:9183-9205`; `S/Packets.cpp:9318-9346`; `K/Ctrl_tooltip.cpp:132-133`; `K/Ctrl_tooltip.cpp:252-268` |
| `element_damage` (Element damage) | int 0-100 | The item's elemental power. While equipped it is added to the wearer's element pool for `element`; the client tooltip shows it as elemental damage. See `docs/combat.md` for the multiplier. | 0 none; typical 0-100. | `P/items.toml`; `S/Packets.cpp:3113-3114`; `S/Packets.cpp:3191-3192`; `K/Ctrl_tooltip.cpp:252-268` |
| `weight` (Weight) | int 0-252 | Server adds weight per item to carried weight (including equipped gear) and blocks attacking or casting when carried weight is more than 2 over max weight; the client uses weight for pickup, shop, chest and locker checks and shows it in status/hover text. | 0 for weightless; typical 1-200; max weight is adjusted STR + 70 capped for display. | `P/items.toml`; `S/Itemvalues.cpp:326-336`; `S/Packets.cpp:9089-9091`; `S/Packets.cpp:9511-9512`; `S/Packets.cpp:2092-2094`; `K/Ctrl_inventory.cpp:873`; `K/Ctrl_inventory.cpp:1920-1936`; `K/Sys_mouse.cpp:3088-3090`; `K/Ctrl_shop.cpp:278-279`; `K/Ctrl_chest.cpp:85-87`; `K/Ctrl_locker.cpp:257-259` |
| `reserved_weapon_target_area` (Reserved (weapon target area)) | int 0-252, reserved | Hidden/reserved byte preserved for byte identity. Server never reads it. Client 0.3.29K shows values 1-5 as `aoe:` in item tooltips, with 2-5 labelled 3x3 to 9x9; test data stores 0 or 100. | Leave as imported; do not rename to `aoe_area` in this preset. | `P/items.toml`; `docs/schema.md`; `S/Itemvalues.cpp:166`; `S/Itemvalue.h:85`; `K/Ctrl_tooltip.cpp:237-249` |
| `size` (Inventory size) | enum ItemSize | Client inventory grid footprint: 0-3 are one column wide (1 to 4 rows), 4-7 are two columns wide (1 to 4 rows); also used for notification icon offsets and paperdoll slot offsets. Server stores it but does not use it. | 0 for 1x1; 5 for 2x2; 7 for 2x4. | `P/items.toml`; `K/Ctrl_inventory.cpp:760-810`; `K/Ctrl_inventory.cpp:1400-1430`; `K/Ctrl_inventory.cpp:1665-1725`; `K/Ctrl_notification.cpp:79`; `K/Ctrl_notification.cpp:194-208`; `S/Itemvalues.cpp:165`; `S/Itemvalue.h:84` |

---

## NPCs (`npcs`, ENF)

An NPC record is one row of `pub/dtn001.enf` and later parts. The server uses
it for combat stats, behaviour selection, drops, talk and boss/child logic;
the client loads the same record for the sprite, name, type-driven clicks,
minimap markers, boss bars and the NPC memo (`S/Npcvalues.cpp:81-108`,
`S/Npcvalues.cpp:289-319`, `K/Npcvalues.cpp:149-182`, `K/Npcvalues.cpp:160-180`).

### NPC enum: NpcType

`P/npcs.toml`: Friendly 0, Passive 1, Aggressive 2, Reserved3 3,
Reserved4 4, Reserved5 5, Shop 6, Inn 7, Reserved8 8, Bank 9, Barber 10, Guild
11, Priest 12, Lawyer 13, Trainer 14, Quest 15. The 0.3.29K client names 3-5
Untargetable, Monster4 and Monster5 (`K/Npcvalues.h:14-31`).

### NPC type rules

- **Combat fields and sections:** `hp`, `tp`, `min_damage`, `max_damage`,
  `accuracy`, `evade`, `armor`, `return_damage`, `element`, `element_damage`,
  `element_weakness`, `element_weakness_damage`, `level` and `experience`, and
  the `Stats` and `Combat` sections, apply through the schema condition
  `applies = { field = "type", flag = "combat" }`. The preset's
  `[enum_flags.NpcType] combat` default is types 1–5: Passive, Aggressive,
  Reserved3, Reserved4 and Reserved5. The server accepts NPC types 1–5 as
  attack and spell targets (`S/Packets.cpp:9229-9230, 9739`); the 0.3.29K
  client can click-target Passive, Aggressive, Monster4 and Monster5 while
  type 3 is Untargetable (`K/Sys_mouse.cpp:3178-3183`). A project can edit the
  flag to make another type fightable or remove one; the editor's applicable
  fields, tooltips and drops follow it. Friendly
  and service NPCs outside the flag disable them.
- **`behavior_id`:** applies only to Shop, Inn, Trainer, Quest, Passive and
  Aggressive. Its cases present Shop (ref `shops`), Inn (ref `inns`), Trainer
  (ref `skill_masters`), Quest (ref `quests`) and, for Passive/Aggressive,
  **Kill-steal protection** as a choice: 0 Protected (only the first attacker
  and that attacker's party can damage the NPC), any other value Unprotected
  (anyone can attack it; values above 1 are kept and behave like Unprotected).
  The field keeps its polymorphic `ref = { by = "type", map = ... }` for core
  reference resolution; other NPC types disable it.
- **Drops:** the attached `drops` list and its `Drops` section apply through
  the same `flag = "combat"` condition on the owning NPC's `type` (default
  types 1–5); `talk` applies to every NPC type.
- Sources: `S/Npcvalues.cpp:301`; `S/Packets.cpp:9229-9230, 9739`;
  `K/Sys_mouse.cpp:3147-3183`; the Deep loader reference
  [`reoserv/src/map/map/character/attack.rs:195-205`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/character/attack.rs#L195-L205), `cast_spell.rs:449` (kill-steal
  protection).

### NPC fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `name` (Name) | string, max 252 bytes | Client shows in hover labels, chat names, balloons, boss bars and NPC memo. Server loads it but sends only the NPC id; the client resolves the name locally. | 1-30 characters. | `P/npcs.toml`; `S/Npcvalues.cpp:296`; `K/Sys_npcs.cpp:519-520`; `K/Packetproces.cpp:2294-2301`; `K/Packetproces.cpp:2384-2390`; `K/Ctrl_bossbar.cpp:103-104`; `K/Ctrl_memo.cpp:353-356` |
| `graphic_id` (Graphic) | int 0-64008 | Client selects gfx021 sprite block `40*id+61`; valid ids are 1-240 and 0 draws nothing. Server loads it but does not store it in the live NPC (packets carry the id; client looks up the graphic). | 1-240; 0 for invisible. | `P/npcs.toml`; `K/Npcvalues.cpp:161`; `K/Gfx_mapnpcs.cpp:68`; `K/Gfx_mapnpcs.cpp:243`; `docs/rendering/actors.md:54`; `docs/rendering/actors.md:104-108`; `S/Npcvalues.cpp:297` |
| `race` (Race) | int 0-252 | Loaded by server and client but not read by any server or client gameplay/rendering code. Unused/reserved. | Keep 0. | `P/npcs.toml`; `S/Npcvalues.cpp:298`; `K/Npcvalues.cpp:162`; `docs/rendering/actors.md:60` |
| `boss` (Boss) | int 0-64008 (checkbox) | Non-zero marks a boss: server treats a boss spawn as the map boss, alerts child NPCs when it is hit and kills children when it dies (all its checks are `> 0`); client shows a boss health bar and status icon when >= 1, one rank icon at 1 and two rank icons at >= 2 (values > 2 are the same as 2), uses the stronger minimap marker at >= 2, and marks the map as having a boss. The editor checks any non-zero value and writes 1 (on) or 0 (off) only when toggled, so a 2+ value survives until it is toggled. | 0 normal; 1 boss; 2+ boss with two rank icons. | `P/npcs.toml`; `S/Npcvalues.cpp:299`; `S/Mapcontrol.cpp:932`; `S/Npccontrol.cpp:86-87`; `S/Packets.cpp:9350-9351`; `S/Packets.cpp:9375-9377`; `S/Mapcontrol.cpp:357-396`; `K/Ctrl_bossbars.cpp:123-127`; `K/Ctrl_bossbar.cpp:84-95`; `K/Mapprotection.cpp:203-205`; `K/Gfx_interface.cpp:2855-2861` |
| `child` (Child) | int 0-64008 (checkbox) | Non-zero marks a boss child/minion: child waits to respawn until the boss is alive, turns aggressive when the boss is hit and dies when the boss dies; client shows a child minimap marker. The editor checks any non-zero value and writes 1 (on) or 0 (off) only when toggled. | 0 normal; 1 for boss minions. | `P/npcs.toml`; `S/Npcvalues.cpp:300`; `S/Mapcontrol.cpp:930-933`; `S/Npccontrol.cpp:73-74`; `S/Npccontrol.cpp:86-87`; `S/Mapcontrol.cpp:357-396`; `K/Gfx_interface.cpp:2851-2853` |
| `type` (Type) | enum NpcType | Selects behaviour: 0 friendly, 1 passive, 2 aggressive (server sets always-aggressive at map load), 3-5 monster/fight types, 6 shop, 7 inn, 9 bank, 10 barber, 11 guild, 12 priest, 13 law/marriage, 14 trainer, 15 quest. Which types can be fought is the project schema's `combat` flag (preset default types 1–5: Passive, Aggressive, Reserved3, Reserved4, Reserved5; server allows attacking 1-5 while the 0.3.29K client click-targets 1, 2, 4, 5 and treats 3 as untargetable). Server and client use the type to open the matching interaction. | Use 6/7/9/10/11/12/13/14/15 only when `behavior_id` or the matching UI applies. | `P/npcs.toml`; `S/Npcvalues.cpp:301`; `S/Mapcontrol.cpp:925-929`; `S/Packets.cpp:3593-3596`; `S/Packets.cpp:3871-3873`; `S/Packets.cpp:3999-4000`; `S/Packets.cpp:4074-4077`; `S/Packets.cpp:5275-5277`; `S/Packets.cpp:5441-5442`; `S/Packets.cpp:5688-5689`; `S/Packets.cpp:5871-5872`; `S/Packets.cpp:6023-6024`; `S/Packets.cpp:9282-9284`; `K/Sys_mouse.cpp:3147-3183`; `K/Gfx_interface.cpp:2849-2883` |
| `behavior_id` (Behaviour id) | int 0-64008, ref by type | Applies only to Shop, Inn, Trainer, Quest, Passive and Aggressive; other types disable the field. Cases present: Shop → `shops`; Inn → `inns` (inn lookups use `behavior_id - 1` as the 0-based record index); Trainer → `skill_masters`; Quest → a free quest behaviour id (quest rules reference it; a quest is usually started by talking to the NPC whose behaviour id equals its quest id, and other quest NPCs use any id referenced by rules/actions); Passive/Aggressive → **Kill-steal protection** choice Protected (0) / Unprotected (other values, above 1 kept). 0 = only the first attacker and that attacker's party can damage the NPC; any other value = anyone can attack it. For service types other than Quest the value is the matching record id. | For Shop/Inn/Trainer it must point at an existing row in the table selected by `type` (see `docs/validation.md` `behavior-target-missing`); for Quest any behaviour id is valid, and only a missing/zero id is reported. | `P/npcs.toml`; `S/Npcvalues.cpp:367-381`; `S/Packets.cpp:3593-3599`; `S/Packets.cpp:3999-4008`; `S/Packets.cpp:5441-5444`; `S/Packets.cpp:5688-5694`; `docs/validation.md` |
| `hp` (HP) | int 0-16194276 | Maximum hit points at spawn. Server clamps values below 1 to 1 in memory and uses this as max HP for health percentages and combat; client keeps the stored value and shows it in the NPC memo (health-bar percent itself arrives in packets). | 50-5000 typical; must be >= 1 for sensible server HP. | `P/npcs.toml`; `S/Npcvalues.cpp:303`; `S/Npcvalues.cpp:317-318`; `S/Npcvalues.cpp:352-363`; `S/Npccontrol.cpp:100-103`; `S/Packets.cpp:9359`; `K/Npcvalues.cpp:167`; `K/Ctrl_memo.cpp:360` |
| `tp` (TP) | int 0-64008 | Loaded by server and client; the server does not copy it into live NPCs and the client only displays it in the NPC memo. Unused in gameplay. | Keep 0. | `P/npcs.toml`; `S/Npcvalues.cpp:304`; `K/Npcvalues.cpp:168`; `K/Ctrl_memo.cpp:361` |
| `min_damage` (Minimum damage) | int 0-64008 | Minimum melee damage per hit dealt by the NPC; copied to each spawned NPC and used with `max_damage` and the target's armor in combat. | 1-100 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:305`; `S/Mapcontrol.cpp:934`; `S/Npccontrol.cpp:407-423`; `K/Ctrl_memo.cpp:363-365` |
| `max_damage` (Maximum damage) | int 0-64008 | Maximum melee damage per hit dealt by the NPC; keep at least `min_damage`. | 5-200 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:306`; `S/Mapcontrol.cpp:935`; `S/Npccontrol.cpp:414-420`; `K/Ctrl_memo.cpp:363-365` |
| `accuracy` (Accuracy) | int 0-64008 | NPC hit chance compared with the target player's evasion. | 10-200 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:307`; `S/Mapcontrol.cpp:936`; `S/Npccontrol.cpp:407-412`; `K/Ctrl_memo.cpp:366` |
| `evade` (Evade) | int 0-64008 | NPC evasion compared with a player attacker's accuracy. | 0-100 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:308`; `S/Mapcontrol.cpp:937`; `S/Packets.cpp:9302-9303`; `K/Ctrl_memo.cpp:367` |
| `armor` (Armor) | int 0-64008 | NPC armor that reduces incoming physical damage. | 0-100 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:309`; `S/Mapcontrol.cpp:938`; `S/Npccontrol.cpp:414-415`; `K/Ctrl_memo.cpp:368` |
| `return_damage` (Return damage) | int 0-252 | Loaded by server and client but not copied to live NPCs or used by combat; no client display path. Unused/reserved. | Keep 0. | `P/npcs.toml`; `S/Npcvalues.cpp:310`; `S/Npcvalue.h:20`; `K/Npcvalues.cpp:174`; `K/Npcvalue.h:26` |
| `element` (Element) | enum Element | Client shows its icon in the NPC hover label; server loads it but does not copy it to live NPCs and does not use it for combat. | 0 none; 1-6 for element-themed NPCs. | `P/npcs.toml`; `S/Npcvalues.cpp:311`; `K/Npcvalues.cpp:175`; `K/Sys_npcs.cpp:519-520`; `K/Gfx_playername.cpp:67-69` |
| `element_damage` (Element damage) | int 0-64008 | Loaded by server and client but not read beyond loading. Unused/reserved. | Keep 0. | `P/npcs.toml`; `S/Npcvalues.cpp:312`; `K/Npcvalues.cpp:176` |
| `element_weakness` (Element weakness) | enum Element | Element the NPC attacks with and is weak to (paired with `element_weakness_damage`): server writes it into the live NPC's weakness table and uses it for outgoing attacks and incoming hit multipliers; client Discover popup shows it. | 0 none; 1-6 for elemental NPCs; 0 disables elemental bonuses. | `P/npcs.toml`; `S/Npcvalues.cpp:313`; `S/Mapcontrol.cpp:939-943`; `S/Npccontrol.cpp:425-449`; `S/Packets.cpp:9320-9345`; `K/Npcvalues.cpp:177`; [`eo-verity/client/adapt/Fixes03.cpp:14-19`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/adapt/Fixes03.cpp#L14-L19) |
| `element_weakness_damage` (Element weakness damage) | int 0-100 | Power used with `element_weakness` in the server's `Combat_CalcElementMult` for both outgoing NPC attacks and incoming hits; client loads it but does not use it in combat. | 0-100 typical; 0 disables the bonus. | `P/npcs.toml`; `S/Npcvalues.cpp:314`; `S/Mapcontrol.cpp:942-943`; `S/Npccontrol.cpp:431-448`; `S/Packets.cpp:9322-9345`; `K/Npcvalues.cpp:178` |
| `level` (Level) | int 0-252 | Loaded by server and client; server does not copy it to live NPCs or use it in combat. Client shows it in the NPC memo title. Char-encoded, so validation caps it at 252 (the project level cap is 253). | 1-100 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:315`; `K/Npcvalues.cpp:179`; `K/Ctrl_memo.cpp:353` |
| `experience` (Experience) | int 0-16194276 | Server awards it to the killer (shared by party) on NPC death; client loads it and shows it in the NPC memo. | 5-1000 typical. | `P/npcs.toml`; `S/Npcvalues.cpp:316`; `S/Npcvalues.cpp:338-349`; `S/Packets.cpp:9364-9366`; `K/Npcvalues.cpp:180`; `K/Ctrl_memo.cpp:358` |

---

## Spells and skills (`spells`, ESF pub)

A spell record is one row of `pub/dsl001.esf` and later parts. Both server and
client load its name, chant, graphics, costs, type, targeting and combat/heal
numbers (`S/Skillvalues.cpp:75-153`, `K/Skillvalues.cpp:158-194`). The server
uses only a subset of the fields in `Spell_Execute`; the client uses the rest
for casting UI, tooltips, icons and effects (`S/Packets.cpp:9505-10008`,
`K/Ctrl_tooltip.cpp:444-570`, `K/Ctrl_spells.cpp:781-930`).

### Spell enums

- **SkillNature** (`P/spells.toml`): Spell 0, Skill 1.
- **SkillType** (`P/spells.toml`): Heal 0, Attack 1, Bard 2, Discover 3.
- **SkillTargetRestrict** (`P/spells.toml`): Npc 0, Friendly 1, Opponent
  2.
- **SkillTargetType** (`P/spells.toml`): Normal 0, Self 1, Reserved2 2,
  Group 3.
- **Element** (`P/spells.toml`): None 0 through Fire 6.

### Spell fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `name` (Name) | string, max 252 bytes | Client shows in spell/skill panels, hotkeys, trainer lists, notifications and tooltips. Server loads but does not use the name in gameplay. | 1-30 characters. | `P/spells.toml`; `S/Skillvalues.cpp:120`; `K/Ctrl_tooltip.cpp:459-462`; `K/Gfx_interface.cpp:2297-2330` |
| `chant` (Chant) | string, max 252 bytes | Client shows these words above the caster during the cast; it calls the field `shout`. Server stores it but does not send or use it. | Short phrase; may be empty. | `P/spells.toml`; `S/Skillvalues.cpp:121`; `K/Skillvalues.cpp:161-162`; `K/Ctrl_spells.cpp:880-894`; `K/Packetproces.cpp:1691-1693` |
| `icon_id` (Icon) | int 0-64008 | Client uses gfx025 resource `icon+100` for spell/skill panels, hotkeys, notifications and selection. Server ignores it. | 1-100 typical. | `P/spells.toml`; `K/Skillvalues.cpp:164`; `K/Gfx_mapicons.cpp:41,60`; `K/Gfx_interface.cpp:2298-2329`; `K/Ctrl_notification.cpp:111-115` |
| `graphic_id` (Effect graphic) | int 0-64008 | Client plays gfx024 effect layers starting at `3*graphic_id+98` when the spell casts; server sends the spell id and does not use the graphic. 0 means no effect in practice. | 1-50 typical. | `P/spells.toml`; `K/Skillvalues.cpp:165`; `K/Packetproces.cpp:1702-1706`; `K/Packetproces.cpp:1942-1946`; `docs/rendering/effects.md:422-445` |
| `tp_cost` (TP cost) | int 0-64008 | Server checks and subtracts TP when casting (target, self or group); refuses if caster has less. Client pre-checks mana/TP and shows `Xtp` in tooltip. | 0 free; typical 5-100. | `P/spells.toml`; `S/Skillvalues.cpp:212-222`; `S/Packets.cpp:9579-9590`; `S/Packets.cpp:9925-9939`; `S/Packets.cpp:9983-9996`; `K/Ctrl_spells.cpp:809-816`; `K/Ctrl_tooltip.cpp:560-561` |
| `sp_cost` (SP cost) | int 0-64008 | Client shows `Xsp` and subtracts stamina (SP) from status when a spell response arrives; server never reads it. Client-side stamina cost only. | 0-50 typical. | `P/spells.toml`; `S/Skillvalues.cpp:126`; `K/Skillvalues.cpp:167`; `K/Ctrl_tooltip.cpp:562-563`; `K/Packetproces.cpp:1707-1711`; `K/Packetproces.cpp:1782-1783`; `K/Packetproces.cpp:2096-2099` |
| `cast_time` (Cast time) | int 0-252, `units` | Cast time units; 0 is instant. Original server: expects `30*cast_time` hundredths of a real second (0.30 s per unit) after the chant's client timestamp and refuses elderly casts, with late casts accepted (`S/Packets.cpp:9520-9522,9570-9573`; client timestamp is `Now()/10`, `K/Packetoperations.cpp:362-371`). EOSERV: waits `0.47*cast_time` real seconds and checks timestamps within about 0.47-0.50 s per unit (`../etheos/src/handlers/Spell.cpp:43,73-82,121-130,151-160`). REOSERV: expects 30 hundredths (0.30 s) per unit like the original ([`reoserv/src/player/player/handlers/spell.rs:39-41`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/player/player/handlers/spell.rs#L39-L41)). Game client: casts for `4*cast_time` controller ticks and uses the same for shout duration (`K/Ctrl_spells.cpp:880-895,912-925`), each tick 120 ms (every 20th 6 ms timer tick, `K/TMainForm.cpp:500,1345-1370`), so 0.48 s per unit. | Typical 1-10. | `P/spells.toml`; `S/Skillvalues.cpp:237-249`; `S/Packets.cpp:9520-9522`; `K/Ctrl_spells.cpp:918`; `K/Packetproces.cpp:1691-1693`; `../etheos/src/handlers/Spell.cpp:43,73-82`; [`reoserv/src/player/player/handlers/spell.rs:39-41`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/player/player/handlers/spell.rs#L39-L41) |
| `nature` (Nature) | enum SkillNature | Client reads this as `category` and uses it as the status-message category (`category + 7`) and spell/skill tab grouping. Server does not read it. | 0 spell, 1 skill. | `P/spells.toml`; `S/Skillvalues.cpp:128`; `K/Skillvalues.cpp:169`; `K/Ctrl_spells.cpp:207`; `K/Ctrl_spells.cpp:852`; `K/Ctrl_skills.cpp:148` |
| `reserved_esf_constant` (Reserved (ESF constant)) | int 0-252, reserved | Hidden reserved byte preserved for byte identity; neither server nor client reads it for gameplay. Client calls it `spare_byte`; test data often stores 0 or 1. | Leave as imported. | `P/spells.toml`; `docs/schema.md`; `S/Skillvalues.cpp:129`; `K/Skillvalues.cpp:170` |
| `type` (Type) | enum SkillType | Server acts on 0 Heal and 1 Attack; client additionally routes 2 Bard to the musician window and 3 Discover to a weakness-popup/target flow; tooltips label all four. | 0 heal, 1 attack, 2 bard, 3 discover. | `P/spells.toml`; `S/Skillvalues.cpp:200-210`; `S/Packets.cpp:9578-9579`; `S/Packets.cpp:9604-9661`; `S/Packets.cpp:9982-9995`; `K/Ctrl_spells.cpp:830-846`; `K/Ctrl_tooltip.cpp:476-500` |
| `element` (Element) | enum Element | Server uses it for spell attack damage against players and NPCs via the elemental multiplier; client shows the element icon and extended-tooltip damage line. | 0 none; 1-6 for elemental attack spells. | `P/spells.toml`; `S/Skillvalues.cpp:175-186`; `S/Packets.cpp:9662-9684`; `S/Packets.cpp:9779-9805`; `K/Ctrl_tooltip.cpp:468-471`; `K/Ctrl_tooltip.cpp:520-535` |
| `element_power` (Element power) | int 0-100 | Passed to the server's elemental multiplier for attack spells; shown in attack-spell extended tooltips as elemental damage. | 0-100 typical. | `P/spells.toml`; `S/Skillvalues.cpp:182-183`; `S/Gamecontrol.cpp:92-105`; `K/Ctrl_tooltip.cpp:520-522` |
| `target_restrict` (Target restriction) | enum SkillTargetRestrict | Client uses it as `selected_target_kind`: 0 allows NPC targeting, 1 player/friendly targeting, 2 both; server does not validate it. | 0 NPC spell, 1 friendly/self spell, 2 opponent/any-target spell. | `P/spells.toml`; `S/Skillvalues.cpp:133`; `K/Ctrl_spells.cpp:854`; `K/Sys_mouse.cpp:3026-3028`; `K/Sys_mouse.cpp:3048-3050` |
| `target_type` (Target type) | enum SkillTargetType | Server uses 0 normal targeted cast, 1 self-cast (`AC_SELF`), 3 group cast (`AC_GROUP`); 2 causes early return in `AC_TARGET`. Client treats 0/2 as awaiting a target, 1 as self, 3 as group. | 0 normal, 1 self heal, 3 group heal; 2 reserved. | `P/spells.toml`; `S/Skillvalues.cpp:188-198`; `S/Packets.cpp:9567-9575`; `S/Packets.cpp:9913-9921`; `S/Packets.cpp:9971-9979`; `K/Ctrl_spells.cpp:847-893`; `K/Ctrl_tooltip.cpp:478-483` |
| `target_time` (Target time) | int 0-252, `units` | Reserved for buff/debuff duration in eo-protocol; the original server only stores it (`S/Skillvalues.cpp:135`; no getter), EOSERV does not read it ([`etheos/src/eodata.cpp:296-309`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/src/eodata.cpp#L296-L309)), REOSERV loads it but never reads it ([`reoserv/src/utils/load_spell_file.rs:55`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/utils/load_spell_file.rs#L55)), and the game client only stores it (`K/Skillvalues.cpp:176`). | Leave 0. | `P/spells.toml`; `S/Skillvalues.cpp:135`; `K/Skillvalues.cpp:176`; [`etheos/src/eodata.cpp:296-309`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/src/eodata.cpp#L296-L309); [`reoserv/src/utils/load_spell_file.rs:55`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/utils/load_spell_file.rs#L55) |
| `reserved_skill_range_area` (Reserved (skill range area)) | int 0-252, reserved | Hidden reserved byte preserved for byte identity; server never uses it. 0.3.29K client calls it `area` and shows 1-5 as `aoe` (2-5 as 3x3 to 9x9) in extended tooltips. | Leave as imported. | `P/spells.toml`; `docs/schema.md`; `S/Skillvalues.cpp:136`; `K/Skillvalues.cpp:177`; `K/Ctrl_tooltip.cpp:473`; `K/Ctrl_tooltip.cpp:501-512` |
| `max_skill_level` (Maximum skill level) | int 0-253 | Loaded by server and client but not read by server or client gameplay code. Unused/reserved. Capped at the game level cap 253 (project `formulas.toml max_level` may lower it further). | Keep imported value or 0. | `P/spells.toml`; `S/Skillvalues.cpp:124`; `S/Skillvalue.h:24`; `K/Skillvalues.cpp:178`; `K/Skillvalue.h:10` |
| `min_damage` (Minimum damage) | int 0-64008 | For Attack spells, added to the caster's minimum damage before the damage roll against players or NPCs; client tooltip shows `min-max`. | 5-500 typical. | `P/spells.toml`; `S/Skillvalues.cpp:160-172`; `S/Packets.cpp:9647-9657`; `S/Packets.cpp:9763-9773`; `K/Ctrl_tooltip.cpp:515-518` |
| `max_damage` (Maximum damage) | int 0-64008 | For Attack spells, added to the caster's maximum damage; keep at least `min_damage`. | 10-800 typical. | `P/spells.toml`; `S/Skillvalues.cpp:161-172`; `S/Packets.cpp:9647-9657`; `S/Packets.cpp:9763-9773`; `K/Ctrl_tooltip.cpp:515-518` |
| `accuracy` (Accuracy) | int 0-64008 | Loaded; 0.3.29K client shows `Xhit` in extended spell tooltip only. Original server does not use it in combat. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:139`; `S/Skillvalue.h:37`; `K/Ctrl_tooltip.cpp:537-547` |
| `evade` (Evade) | int 0-64008 | Client tooltip shows `Xeva` and `aid+`; server does not use it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:140`; `K/Ctrl_tooltip.cpp:539-553` |
| `armor` (Armor) | int 0-64008 | Client tooltip shows `Xar`; server does not use it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:141`; `K/Ctrl_tooltip.cpp:541-553` |
| `return_damage` (Return damage) | int 0-252 | Client tooltip shows `Xrd` and `r.dam+`; server does not use it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:142`; `K/Ctrl_tooltip.cpp:543-558` |
| `hp_heal` (HP heal) | int 0-64008 | For Heal spells, HP restored to the target, self or each party member; group heals require at least 1. Client tooltip shows the heal amount; server applies and clamps to max HP. | 50-1000 typical. | `P/spells.toml`; `S/Skillvalues.cpp:224-234`; `S/Packets.cpp:9604-9609`; `S/Packets.cpp:9926-9951`; `S/Packets.cpp:9984-9999`; `K/Ctrl_tooltip.cpp:475-483` |
| `tp_heal` (TP heal) | int 0-64008 | Loaded with the spell; neither original server nor client reads it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:144`; `S/Skillvalue.h:44`; `K/Skillvalues.cpp:186`; `K/Skillvalue.h:27` |
| `sp_heal` (SP heal) | int 0-252 | Loaded with the spell; neither original server nor client reads it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:145`; `K/Skillvalues.cpp:187` |
| `str` (STR bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:146`; `K/Skillvalues.cpp:188` |
| `intl` (INT bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:147`; `K/Skillvalues.cpp:189` |
| `wis` (WIS bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:148`; `K/Skillvalues.cpp:190` |
| `agi` (AGI bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:149`; `K/Skillvalues.cpp:191` |
| `con` (CON bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:150`; `K/Skillvalues.cpp:192` |
| `cha` (CHA bonus) | int 0-64008 | Loaded with the spell; neither server nor client applies it. | Keep 0. | `P/spells.toml`; `S/Skillvalues.cpp:151`; `K/Skillvalues.cpp:193` |

---

## Classes (`classes`, ECF)

A class record is one row of `pub/dat001.ecf` and later parts. It is
positional (class id = 1-based row). The server adds the class's base stats
and converts adjusted stats into combat values using `stat_group`
(`S/Packets.cpp:8408-8468`). The client displays the class name and uses
`parent_type` for requirement inheritance; it does not compute stats locally
(they arrive in server stat packets) (`K/Classvalues.cpp:148-160`,
`K/Packetproces.cpp:4321-4340`).

### Class fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `name` (Name) | string, max 252 bytes | Client shows the class name in character book, paperdoll, online player list, shop and trainer requirement text and item tooltips. Server loads it but does not send it; the client looks it up by class id. | 1-20 characters. | `P/classes.toml`; `S/Classvalues.cpp:102`; `K/Classvalues.cpp:148-150`; `K/Packetproces.cpp:4917-4920`; `K/Packetproces.cpp:4968-4971`; `K/Ctrl_tooltip.cpp:370-374` |
| `parent_type` (Parent class) | int 0-252, ref classes | Requirement ancestry only: server `ClassMatches` and client `IsDescendantOf` walk `parent_type` from the character's class until finding the required class; 0 means no parent. Stats are not inherited from the parent. | 0 for base classes; parent class id for advanced classes. | `P/classes.toml`; `S/Classvalues.cpp:119-131`; `K/Classvalues.cpp:235-246`; `K/Ctrl_inventory.cpp:325-327`; `K/Ctrl_learn.cpp:263-267` |
| `stat_group` (Stat group) | int 0-4 | Server selects one of four stat weightings (0-3) that turn adjusted STR/INT/WIS/AGI/CON into min/max damage, accuracy, evasion and armor; group 4 (Peasant, used by the shipped Peasant class) adds only the base class stats and no group conversion. Client loads it but does not use it. See `docs/combat.md`. | 0-3 for the four combat groups; 4 for Peasant. | `P/classes.toml`; `S/Packets.cpp:8430-8467`; `K/Classvalues.cpp:153` |
| `str` (STR) | int 0-64008 | Added to the character's adjusted STR when the class is applied; this affects combat through `stat_group`. Client loads it but does not compute stats from it. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:105`; `S/Packets.cpp:8413-8419`; `K/Classvalues.cpp:154` |
| `intl` (INT) | int 0-64008 | Added to adjusted INT when the class is applied. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:106`; `S/Packets.cpp:8414-8419`; `K/Classvalues.cpp:155` |
| `wis` (WIS) | int 0-64008 | Added to adjusted WIS when the class is applied. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:107`; `S/Packets.cpp:8415-8419`; `K/Classvalues.cpp:156` |
| `agi` (AGI) | int 0-64008 | Added to adjusted AGI when the class is applied. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:108`; `S/Packets.cpp:8416-8419`; `K/Classvalues.cpp:157` |
| `con` (CON) | int 0-64008 | Added to adjusted CON when the class is applied. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:109`; `S/Packets.cpp:8417-8419`; `K/Classvalues.cpp:158` |
| `cha` (CHA) | int 0-64008 | Added to adjusted CHA when the class is applied. | 1-30 typical. | `P/classes.toml`; `S/Classvalues.cpp:110`; `S/Packets.cpp:8418-8419`; `K/Classvalues.cpp:159` |

---

## Shops (`shops`, `dts001.esf` vanilla; `serv_shops.epf` Deep)

A shop record is owned by a Shop NPC through `behavior_id`. The server stores
trades and crafts; the client never loads the shop file and receives the shop
name, trades and crafts in the open packet (`S/Shopvalues.cpp:23-87`,
`S/Shopvalues.cpp:267-311`, `K/Packetproces.cpp:3525-3561`,
`K/TMainForm.cpp:428-431`). Deep layout differences (`min_level`/`max_level`
as shorts) are described in `docs/schema.md`.

### Shop fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `behavior_id` (Behaviour id) | int 0-64008, roles id | Identifies the shop; must match the Shop NPC's `behavior_id`. The server matches it in the open-data builder and uses it as a 1-based list index in buy/sell/craft helpers, so records should be sequential from 1. Omitted from record TOML (id lock). | 1, 2, 3, ... sequential; never 0 for a used shop. | `P/shops.toml`; `docs/project.md:144-157`; `S/Shopvalues.cpp:122-143`; `S/Shopvalues.cpp:222-241`; `S/Shopvalues.cpp:268-276`; `S/Packets.cpp:3593-3599`; `K/Packetproces.cpp:3525-3531` |
| `name` (Name) | string, max 252 bytes | Sent in the shop open header; client displays it as the shop window name. | 1-30 characters. | `P/shops.toml`; `S/Shopvalues.cpp:277-279`; `K/Packetproces.cpp:3526-3531` |
| `min_level` (Minimum level) | int 0-252 | Stored and loaded by server, never enforced or sent; client does not load shop files. Unused by both original programs. Char-encoded in vanilla (Deep stores a short). | Set 0 unless a custom server enforces it. | `P/shops.toml`; `S/Shopvalues.cpp:56`; `S/Shopvalue.h:29`; `K/TMainForm.cpp:428-431` |
| `max_level` (Maximum level) | int 0-252 | Stored and loaded by server, never enforced or sent; client does not load shop files. Unused by both original programs. Char-encoded in vanilla (Deep stores a short). | Set 252 or 0 unless a custom server enforces it. | `P/shops.toml`; `S/Shopvalues.cpp:57`; `S/Shopvalue.h:30` |
| `class_requirement` (Class) | int 0-252, ref classes | Stored and loaded by server, never enforced or sent; client does not load shop files. Unused by both original programs. | Set 0 unless a custom server enforces it. | `P/shops.toml`; `S/Shopvalues.cpp:58`; `S/Shopvalue.h:31`; `K/TMainForm.cpp:428-431` |
| `trades` (Trades) | list of trade structs, max 64008 | Sent to client as 9 bytes per row; a row is shown for buying when `buy_price > 0` and for selling when `sell_price > 0`. Server buy/sell searches this list by item id and computes price times amount. | Order is cosmetic; omit unused rows (or set both prices 0). | `P/shops.toml`; `S/Shopvalues.cpp:280-290`; `K/Packetproces.cpp:3532-3545`; `S/Shopvalues.cpp:221-265` |
| `trades.item_id` (Item) | int 0-64008, ref items | Item sold or bought by this trade row. | Existing item id. | `P/shops.toml`; `S/Shopvalues.cpp:232-236`; `S/Shopvalues.cpp:255-259`; `K/Packetproces.cpp:3535-3536` |
| `trades.buy_price` (Buy price) | int 0-16194276, gold | Price in gold the player pays for one item when buying; server multiplies by amount and removes that much gold (item 1). 0 means the item is not sold by the shop and is hidden from the buy list. | 1-100000 typical; 0 to disable buying. | `P/shops.toml`; `S/Shopvalues.cpp:222-241`; `S/Packets.cpp:3510-3518`; `K/Packetproces.cpp:3539-3541` |
| `trades.sell_price` (Sell price) | int 0-16194276, gold | Price in gold the player receives for one item when selling; server multiplies by amount and adds gold. 0 means the shop refuses the item and it is hidden from the sell list. | Usually lower than `buy_price`; typical 1-50000. | `P/shops.toml`; `S/Shopvalues.cpp:245-265`; `S/Packets.cpp:3556-3560`; `K/Packetproces.cpp:3542-3544` |
| `trades.max_amount` (Max amount) | int 0-100 | Sent to client and used as the maximum quantity in the buy amount box; for selling the client substitutes the player's carried count. Server does not enforce it; it rejects purchase/sell requests over 100 with a ban. | 1-100; 0 blocks buying through the UI. | `P/shops.toml`; `S/Shopvalues.cpp:287`; `S/Packets.cpp:3502-3507`; `S/Packets.cpp:3546-3551`; `K/Ctrl_shop.cpp:273-309`; `K/Ctrl_shop.cpp:347-371` |
| `crafts` (Crafts) | list of craft structs, max 252 | Sent to client as 14 bytes per row (result + four ingredient slots). The client lists recipes and consumes one result per confirmation. | One row per recipe. | `P/shops.toml`; `S/Shopvalues.cpp:291-306`; `K/Packetproces.cpp:3546-3561`; `K/Ctrl_shop.cpp:375-407` |
| `crafts.item_id` (Crafted item) | int 0-64008, ref items | Result item id produced by the recipe. Server gives exactly one item per craft request. | Existing item id. | `P/shops.toml`; `S/Packets.cpp:3408-3478`; `K/Packetproces.cpp:3549` |
| `crafts.ingredients` (Ingredients) | fixed list of 4 ingredient structs | Four ingredient slots; a slot with `item_id <= 0` or `amount <= 0` is ignored. The server requires the player to carry every active ingredient, removes all active ingredients, then adds one result; it also requires at least one active ingredient. | Fill unused slots with 0/0. | `P/shops.toml`; `S/Shopcraft.h:15-26`; `S/Packets.cpp:3412-3478`; `K/Ctrl_crafter.cpp:146-159` |
| `crafts.ingredients.item_id` (Ingredient) | int 0-64008, ref items | Item id required by this ingredient slot; 0 means empty slot. | Existing item id or 0. | `P/shops.toml`; `S/Packets.cpp:3422-3444`; `K/Packetproces.cpp:3550-3557` |
| `crafts.ingredients.amount` (Amount) | int 0-252 | Quantity of this ingredient consumed per craft; 0 means empty slot. Server checks and removes this amount for each active slot. | 1-10 typical. | `P/shops.toml`; `S/Packets.cpp:3422-3476`; `K/Ctrl_crafter.cpp:151-158` |

---

## Skill masters (`skill_masters`, `dsm001.emf` vanilla; `serv_trainers.epf` Deep)

A skill master record is owned by a Trainer NPC through `behavior_id`. The
server stores the skills each trainer teaches and returns them in the open
packet; the client parses that packet and displays the trainer window. The
client does not load the skill master file (`S/Learnvalues.cpp:22-81`,
`S/Learnvalues.cpp:154-190`, `K/Packetproces.cpp:4342-4378`,
`K/TMainForm.cpp:428-431`). Deep layout differences are in
`docs/schema.md`.

### Skill master fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `behavior_id` (Behaviour id) | int 0-64008, roles id | Identifies the master and must match the Trainer NPC's `behavior_id`; server looks up masters by 1-based id and matches it in open data. Omitted from record TOML (id lock). | Sequential 1, 2, 3, ... for used trainers. | `P/skill_masters.toml`; `docs/project.md:144-157`; `S/Learnvalues.cpp:104-146`; `S/Learnvalues.cpp:155-163`; `S/Packets.cpp:5688-5694` |
| `name` (Name) | string, max 252 bytes | Sent in trainer open header; client displays it as the trainer window name. | 1-30 characters. | `P/skill_masters.toml`; `S/Learnvalues.cpp:163-165`; `K/Packetproces.cpp:4345-4349` |
| `min_level` (Minimum level) | int 0-252 | Loaded by server but not enforced or sent; client does not load the file. Unused by both original programs. Char-encoded in vanilla. | Set 0 unless a custom server uses it. | `P/skill_masters.toml`; `S/Learnvalues.cpp:55`; `S/Learnvalue.h:27` |
| `max_level` (Maximum level) | int 0-252 | Loaded by server but not enforced or sent; unused by both original programs. Char-encoded in vanilla. | Set 252 unless a custom server uses it. | `P/skill_masters.toml`; `S/Learnvalues.cpp:56`; `S/Learnvalue.h:28` |
| `class_requirement` (Class requirement) | int 0-252, ref classes | Loaded by server but not enforced or sent; unused by both original programs. | Set 0 unless a custom server uses it. | `P/skill_masters.toml`; `S/Learnvalues.cpp:57`; `S/Learnvalue.h:29` |
| `skills` (Skills) | list of skill structs, max 64008 | Each row is one spell offered by this trainer; server sends them in order and checks each row's requirements on learn. Client adds rows not already known to its offered list. | One row per taught spell. | `P/skill_masters.toml`; `S/Learnvalues.cpp:166-186`; `S/Packets.cpp:5555-5595`; `K/Packetproces.cpp:4350-4377`; `K/Ctrl_learn.cpp:102-133` |
| `skills.skill_id` (Spell) | int 0-64008, ref spells | Spell id taught by this row; server `HasSkill` and `GetSkill` match it by id. | Existing spell id. | `P/skill_masters.toml`; `S/Learnvalues.cpp:104-146`; `S/Packets.cpp:5555-5559` |
| `skills.level_requirement` (Level requirement) | int 0-252, level | Minimum character level to learn; server rejects lower levels and client greys/refuses and shows it. Char-encoded in vanilla (Deep stores a short), so validation caps it at 252. | 1-100 typical. | `P/skill_masters.toml`; `S/Packets.cpp:5566-5567`; `K/Packetproces.cpp:4354-4355`; `K/Ctrl_learn.cpp:271-272`; `K/Ctrl_learn.cpp:446-447` |
| `skills.class_requirement` (Class requirement) | int 0-252, ref classes | Class id required to learn; 0 means any class and descendant classes also qualify. Server checks `ClassMatches`, client checks `IsDescendantOf`. | 0 any; otherwise a base class id. | `P/skill_masters.toml`; `S/Packets.cpp:5560-5565`; `K/Packetproces.cpp:4356-4357`; `K/Ctrl_learn.cpp:263-267` |
| `skills.price` (Price) | int 0-16194276, gold | Gold cost paid to the trainer; server removes gold (item 1) before learning. Client checks gold and displays it as `X gold`. | 100-10000 typical; 0 free. | `P/skill_masters.toml`; `S/Packets.cpp:5590-5595`; `K/Packetproces.cpp:4358`; `K/Ctrl_learn.cpp:268-270`; `K/Ctrl_learn.cpp:460-462` |
| `skills.skill_requirements` (Required spells) | list of 4 ints, default `[0, 0, 0, 0]` | Four prerequisite spell ids; server requires each id above 0 to be known, and ignores 0 slots. Client lists known-required names and checks them. | Prerequisite spell ids or all 0. | `P/skill_masters.toml`; `S/Packets.cpp:5580-5589`; `K/Packetproces.cpp:4359-4366`; `K/Ctrl_learn.cpp:204-228`; `K/Ctrl_learn.cpp:285-288` |
| `skills.str_requirement` (STR requirement) | int 0-64008 | Minimum adjusted STR to learn; server checks and client shows/checks. | 0 none; typical 0-50. | `P/skill_masters.toml`; `S/Packets.cpp:5568-5569`; `K/Ctrl_learn.cpp:273-274`; `K/Ctrl_learn.cpp:448-449` |
| `skills.int_requirement` (INT requirement) | int 0-64008 | Minimum adjusted INT to learn; 0 means none. The project model field always means the INT the runtime checks. **Format mapping:** the vanilla `dsm001.emf` layout writes this field at wire offset +20 (the offset eo-protocol/eolib names `wis_requirement`); the original server checks `adj_intelligence < skill.wis_requirement` at +20 and the 0.3.29K client parses +21 (1-based) as `required_int` (`S/Packets.cpp:5570-5572`, `K/Packetproces.cpp:4368-4376`, `K/Ctrl_learn.cpp:275-278`). The Deep `serv_trainers.epf` layout writes it at +18 because the Deep loader checks `adj_intelligence < skill.int_requirement` there (`load_skill_master_file.rs:123-127`, `learn_skill.rs:66-68`). EOSERV `skills.ini` stores `str,int,wis` semantically and sends wis before int on the wire (`StatSkill.cpp:49-51`). | 0-50 typical. | `P/skill_masters.toml`; `S/Learnvalues.cpp:66-68`; `S/Packets.cpp:5570-5572`; `K/Packetproces.cpp:4368-4376`; `K/Ctrl_learn.cpp:275-278` |
| `skills.wis_requirement` (WIS requirement) | int 0-64008 | Minimum adjusted WIS to learn; 0 means none. **Format mapping:** the vanilla `dsm001.emf` layout writes this field at wire offset +18 (the offset eo-protocol/eolib names `int_requirement`); the original server checks `adj_wisdom < skill.int_requirement` at +18 and the 0.3.29K client parses +19 (1-based) as `required_wis` (`S/Packets.cpp:5570-5572`, `K/Packetproces.cpp:4368-4376`, `K/Ctrl_learn.cpp:275-278`). The Deep `serv_trainers.epf` layout writes it at +20 because the Deep loader checks `adj_wisdom < skill.wis_requirement` there (`load_skill_master_file.rs:123-127`, `learn_skill.rs:66-68`). EOSERV `skills.ini` stores and checks WIS semantically and sends wis first on the wire (`StatSkill.cpp:49-51, 80-81`). | 0-50 typical. | `P/skill_masters.toml`; `S/Learnvalues.cpp:66-68`; `S/Packets.cpp:5570-5572`; `K/Packetproces.cpp:4368-4376`; `K/Ctrl_learn.cpp:275-278` |
| `skills.agi_requirement` (AGI requirement) | int 0-64008 | Minimum adjusted AGI to learn; server checks and client shows/checks. | 0-50 typical. | `P/skill_masters.toml`; `S/Packets.cpp:5574-5575`; `K/Ctrl_learn.cpp:279-280`; `K/Ctrl_learn.cpp:454-455` |
| `skills.con_requirement` (CON requirement) | int 0-64008 | Minimum adjusted CON to learn; server checks and client shows/checks. | 0-50 typical. | `P/skill_masters.toml`; `S/Packets.cpp:5576-5577`; `K/Ctrl_learn.cpp:281-282`; `K/Ctrl_learn.cpp:456-457` |
| `skills.cha_requirement` (CHA requirement) | int 0-64008 | Minimum adjusted CHA to learn; server checks and client shows/checks. | 0-50 typical. | `P/skill_masters.toml`; `S/Packets.cpp:5578-5579`; `K/Ctrl_learn.cpp:283-284`; `K/Ctrl_learn.cpp:458-459` |

---

## NPC drops (`drops`, `dtd001.edf`; `serv_drops.epf` Deep)

Drops are attached to an NPC by `npc_id`. In the schema the `drops` list and
`Drops` section apply through the `combat` flag on the owning NPC's `type`
(preset default types 1–5: Passive, Aggressive, Reserved3, Reserved4,
Reserved5); talk applies to every NPC type. The server loads the
drop file into each NPC's drop list and rolls one drop when the NPC spawns; the chosen item
and amount are held on that spawned NPC and put on the ground when it dies
(`S/Npcvalues.cpp:110-156`, `S/Npcvalues.cpp:256-287`,
`S/Npccontrol.cpp:104-106`, `S/Packets.cpp:9361-9370`). The client never loads
the drop file; it receives the dropped item in kill/hit packets
(`K/TMainForm.cpp:428-431`, `K/Packetproces.cpp:2113-2149`). Deep stores rates
in 1/10000 and scales them to 1/64000 (`docs/schema.md`,
`P/drops.toml` layout).

### Drop list and rolling

`S/Npcvalues.cpp:256-287` rolls `random(64000)` once per NPC spawn (0-63999),
sets `sum = 0`, then walks the drops top to bottom adding `rate` to `sum`. The
first row for which `sum >= roll` is selected and the loop breaks immediately,
whether or not its `min_amount > 0`
(`S/Npcvalues.cpp:266-283`). Row k is therefore selected when the previous
cumulative sum is less than `roll` and the new sum is at least `roll`; as long
as the cumulative total stays at or under
64000, every row's chance is exactly rate/64000 regardless of its position.
For example, rows 19200, 6400 and 640 give 30%, 10% and 1%, with the remaining
(64000 - 26240)/64000 = 59% chance of no drop. Order only matters once the
total exceeds 64000: the row that crosses 64000 keeps only the remainder
(64000 - the previous sum), and rows after it never drop
(`docs/validation.md`). For example, rows 40000 and 40000 give 62.5% for
the first row and 37.5% for the second (its 40000 is truncated to 24000); a
third row after them never drops. Strictly, roll 0 always selects the first
row: when selected rows have `min_amount > 0`, that adds 1/64000 to the first
row and subtracts it from no drop (first row `(rate + 1)/64000`, no drop
`(63999 - total)/64000` while `total <= 63999`); the shorthand percentages use
rate/64000. A selected row with `min_amount = 0`
still consumes its share of the roll and yields nothing (it does not fall
through to later rows). Amount: if `max_amount > min_amount`, the server rolls
uniformly from `min_amount` to `max_amount` inclusive; otherwise it uses
`min_amount` (`S/Npcvalues.cpp:273-281`). The NPC editor's **Simulate drops**
button runs 100,000 kills with this roll and a deterministic seed, showing
each row's simulated chance in a **Simulated** column and the nothing rate in
a summary line (view-only).

### Drop fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `npc_id` (NPC) | int 0-64008, owner/ref npcs | Owning NPC id; server attaches each drop row to the NPC record with that 1-based id. | Existing NPC id. | `P/drops.toml`; `S/Npcvalues.cpp:138-145`; `S/Npcvalues.cpp:207-216`; `docs/project.md:159-162` |
| `drops` (Drops) | list of drop structs, max 64008 | Ordered list of drop rows; rolled once at NPC spawn and stored on that NPC until death. Each row's chance is its rate out of 64000 while the cumulative total stays within 64000; the row crossing 64000 is cut short and later rows never drop. A selected row with `min_amount = 0` yields nothing. | Keep the combined rates at or under 64000. | `P/drops.toml`; `S/Npcvalues.cpp:256-287`; `S/Npccontrol.cpp:104-106`; `S/Packets.cpp:9361-9370` |
| `drops.item_id` (Item) | int 0-64008, ref items | Item put on the ground when this row wins. | Existing item id. | `P/drops.toml`; `S/Npcvalues.cpp:269-281`; `K/Packetproces.cpp:2113-2149` |
| `drops.min_amount` (Minimum amount) | int 0-16194276 | Minimum stack amount; 0 makes the row yield nothing even when its rate wins. | 1 typical. | `P/drops.toml`; `S/Npcvalues.cpp:273-281` |
| `drops.max_amount` (Maximum amount) | int 0-16194276 | Maximum stack amount (inclusive); if not above min_amount, amount is min_amount. | 1-10 typical; must be >= min_amount for a range. | `P/drops.toml`; `S/Npcvalues.cpp:275-281` |
| `drops.rate` (Rate) | int 0-64000, unit 1/64000, role drop_rate | Chance out of 64000 that this row is chosen. Rows are summed top to bottom; while the NPC's total is at or under 64000 this row's chance is rate/64000 regardless of position. The row that crosses 64000 keeps only the remainder and rows after it never drop; validation reports `unreachable-drop` when a row's effective rate is below its stored rate. Deep serv_drops.epf stores 1/10000 and the layout scales 5/32 to this 1/64000 value. | 640 = 1%, 19200 = 30%, 64000 = 100%; order only matters once the total exceeds 64000. | `P/drops.toml`; `S/Npcvalues.cpp:256-287`; `docs/validation.md`; `docs/schema.md` |

---

## Inn (`inns`, `din001.eid`; `serv_inns.epf` Deep)

An inn record defines respawn points, sleep warp, alternate spawn, name and
three citizenship questions/answers. The server looks records up by index
`behavior_id - 1`; the first record is the default home (`home_id = 0`). The
client never loads the inn file; it receives questions, spawn/sleep results and
citizenship status from the server (`S/Innvalues.cpp:21-86`,
`S/Innvalues.cpp:88-163`, `S/Packets.cpp:3880-4008`,
`K/Packetproces.cpp:2818-2858`, `K/TMainForm.cpp:428-431`). Vanilla always
stores three fixed question/answer pairs; Deep stores a count and adds a
discarded sleep-cost field (`docs/schema.md`).

### Inn fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `behavior_id` (Behaviour id) | int 0-64008, roles id | Inn id shared with Inn NPCs; server uses `behavior_id - 1` as the 0-based record index in open, question and sleep handlers. Omitted from record TOML (id lock). | Sequential 1, 2, 3, ...; first record is the default home. | `P/inns.toml`; `docs/project.md:144-157`; `S/Learnvalues.cpp:51`; `S/Packets.cpp:4002-4006`; `S/Packets.cpp:3908-3915`; `S/Innvalues.cpp:88-94` |
| `name` (Name) | string, max 252 bytes | Server sends it as the home name for a character and uses index 0 as the default home name; client shows it in the inn window/title. | 1-30 characters. | `P/inns.toml`; `S/Innvalues.cpp:88-94`; `S/Packets.cpp:3949-3950`; `S/Packets.cpp:3978-3982`; `K/Ctrl_inn.cpp:55-73` |
| `sleep_cost` (Sleep cost) | int 0-16194276, gold | Deep-layout only; original server reads and discards it and vanilla layout has no field. Server actually charges missing HP + TP in gold when sleeping. Unused/reserved. | Keep 0; lost when exporting vanilla. | `P/inns.toml`; `docs/schema.md`; `S/Packets.cpp:3880-3892` |
| `spawn_map` (Spawn map) | int 0-64008, ref maps | Map where citizens respawn after death, on login rescue and on a home Teleport scroll. Server falls back to rescue/start settings if the inn record is missing (e.g. level <= 3 goes to start map). | Existing map id; typical 1-200. | `P/inns.toml`; `S/Innvalues.cpp:113-124`; `S/Packets.cpp:287-301`; `S/Packets.cpp:8275-8300`; `S/Packets.cpp:2738-2753` |
| `spawn_x` (Spawn X) | int 0-249 | X tile of the inn spawn point. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:126-132`; `S/Packets.cpp:299-300` |
| `spawn_y` (Spawn Y) | int 0-249 | Y tile of the inn spawn point. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:134-140`; `S/Packets.cpp:299-300` |
| `sleep_map` (Sleep map) | int 0-64008, ref maps | Map the player warps to after paying the inn sleep cost; a value below 1 prevents sleeping. | Existing map id. | `P/inns.toml`; `S/Innvalues.cpp:96-101`; `S/Packets.cpp:3908-3926` |
| `sleep_x` (Sleep X) | int 0-249 | X tile of the sleep warp destination. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:103-106`; `S/Packets.cpp:3913-3915` |
| `sleep_y` (Sleep Y) | int 0-249 | Y tile of the sleep warp destination. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:108-111`; `S/Packets.cpp:3913-3915` |
| `alternate_spawn_level` (Alternate spawn level) | int 0-252, level | Level threshold: when > 0 and player level >= value, spawn map/X/Y use the alternate coordinates; 0 disables alternate spawn. Char-encoded in vanilla. | 0 disabled; typical 10-50. | `P/inns.toml`; `S/Innvalues.cpp:113-140` |
| `alternate_spawn_map` (Alternate spawn map) | int 0-64008, ref maps | Map id used for the alternate spawn once the level threshold is met. | Existing map id. | `P/inns.toml`; `S/Innvalues.cpp:120-121` |
| `alternate_spawn_x` (Alternate spawn X) | int 0-249 | X tile of the alternate spawn point. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:129-130` |
| `alternate_spawn_y` (Alternate spawn Y) | int 0-249 | Y tile of the alternate spawn point. | Within map bounds. | `P/inns.toml`; `S/Innvalues.cpp:137-138` |
| `questions` (Questions) | list of question/answer structs, max 3 | Up to three pairs; server sends three question tokens separated by break bytes and checks three answers case-insensitively; all three must match to set the player's home to this inn. Vanilla always stores three pairs (missing padded empty); Deep stores count. | 3 pairs typical; empty answers can match empty input, so fill them. | `P/inns.toml`; `S/Innvalues.cpp:142-163`; `S/Packets.cpp:3954-3984`; `K/Packetproces.cpp:2850-2858`; `docs/schema.md` |
| `questions.question` (Question) | string, max 252 bytes | Question text sent to the client and shown one at a time in the inn dialog. | Under 252 bytes. | `P/inns.toml`; `S/Innvalues.cpp:143-155`; `K/Ctrl_inn.cpp:130-141` |
| `questions.answer` (Answer) | string, max 252 bytes | Answer text compared case-insensitively with the player's response. | Under 252 bytes. | `P/inns.toml`; `S/Innvalues.cpp:157-163`; `S/Packets.cpp:3970-3976` |

---

## NPC talk (`talk`, `ttd001.etf`; `serv_chats.epf` Deep)

Talk is attached to an NPC by `npc_id`. Talk applies to every NPC type. The
server loads talk rate and lines, and periodically calls `RollTalk`; if the rate roll succeeds it sends one line
to nearby players. The client never loads the talk file; it receives talk
lines in NPC packets and shows them as chat and a balloon
(`S/Npcvalues.cpp:158-205`, `S/Npcvalues.cpp:231-254`,
`S/Npccontrol.cpp:145-163`, `K/Packetproces.cpp:2384-2390`,
`K/TMainForm.cpp:428-431`). Deep adds a discarded reserved byte
(`docs/schema.md`).

### Talk fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `npc_id` (NPC) | int 0-64008, owner/ref npcs | Owning NPC id; server attaches talk lines to the NPC with that 1-based id. | Existing NPC id. | `P/talk.toml`; `S/Npcvalues.cpp:186-193`; `S/Npcvalues.cpp:220-229`; `docs/project.md:159-162` |
| `reserved_talk_byte` (Reserved (talk byte)) | int 0-252, reserved | Extra char between npc_id and rate in Deep `serv_chats.epf`; the loader reads and discards it and vanilla has no such byte. Hidden for Deep byte identity. Unused/reserved. | Leave 0. | `P/talk.toml`; `docs/schema.md` |
| `rate` (Talk rate) | int 0-100, % | Chance 0-100 that the NPC says a line when its talk roll occurs; server rolls `random(100)` and speaks when `rate > roll` (so 100 = always, 0 = never). The server roll happens every 24th NPC act counter, one NPC in five. | 5-50 typical; 100 for always. | `P/talk.toml`; `S/Npcvalues.cpp:244-249`; `S/Npccontrol.cpp:145-163` |
| `messages` (Messages) | list of message structs, max 252 | Pool of talk lines; server chooses one uniformly with `random(count)` after the rate succeeds. An empty list means no talk. | One or more short lines. | `P/talk.toml`; `S/Npcvalues.cpp:241-249`; `S/Npcvalues.cpp:220-229` |
| `messages.message` (Message) | string, max 252 bytes | One line shown as the NPC's chat message and overhead balloon. | Under 252 bytes. | `P/talk.toml`; `S/Npcvalues.cpp:190-195`; `K/Packetproces.cpp:2384-2390`; `K/Packetproces.cpp:2411-2416` |

---

## Maps (`maps/*.toml`, EMF)

A project map mirrors `maps/NNNNN.emf`: a 46-byte header then NPC spawns,
legacy door keys, chest item spawns, tile-spec rows, warp rows, nine graphic
layers and signs (`crates/eostudio-core/src/map.rs:3-8`,
`crates/eostudio-formats/src/emf.rs:1-10`). Map coordinates are stored as the
raw EO chars; the server adds one to width and height on load
(`S/Mapcontrol.cpp:879-880`), and the 0.3.29K client loops inclusive from 0 to
stored width and height (`docs/rendering/map.md:75-83`,
`docs/validation.md`). Validation reports off-map tiles, warps, spawns,
signs and chests using those bounds (`docs/validation.md`). The client
draws the nine graphic layers and interactable entities; the server reads
spawns, doors, chests, specs and warps for gameplay and does not draw anything
(`K/Mapprotection.cpp:131-490`, `S/Mapcontrol.cpp:874-1045`).

### Map header fields

| Field (label) | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `rid` | pair of ints `[hi, lo]` (EO shorts) | Two signature/checksum shorts at file offsets 4-7. Server stores them as `checksum_high`/`checksum_low` and sends them with the map size when a warp changes maps; client compares local file checksums and size with the server's to accept or download the map. | Keep imported values for byte identity. | `crates/eostudio-core/src/map.rs:35-45`; `S/Mapcontrol.cpp:881-882`; `S/Packets.cpp:8371-8376`; `K/Mapprotection.cpp:77-114`; `K/Mapprotection.cpp:1252-1270` |
| `name` | string, 24-byte encoded field | Client deobfuscates the 24-byte map name and trims at 0xFF; server ignores it. | 1-23 characters. | `crates/eostudio-core/src/map.rs:35-45`; `K/Mapprotection.cpp:161-182`; `S/Mapcontrol.cpp:879-900` |
| `type` | enum: `normal` 0, `pk` 3 | Server uses `pk` (3) for player-vs-player attack targeting; client uses it for PK targeting, map status icon and PK spell checks. | `normal` for safe maps, `pk` for PvP maps. | `crates/eostudio-core/src/map.rs:196-197`; `S/Mapcontrol.cpp:883`; `S/Packets.cpp:9148`; `S/Packets.cpp:9634`; `K/Mapprotection.cpp:163,1328-1331`; `K/TMainForm.cpp:2402-2406`; `K/Sys_mouse.cpp:3052-3053` |
| `timed_effect` | enum: `none` 0, `hp_drain` 1, `tp_drain` 2, `quake1` 3, `quake2` 4, `quake3` 5, `quake4` 6 | Server maps 1 to HP drain, 2 to TP drain and 3-6 to quakes; EffectControl ticks damage/quake packets. Client stores it as `map_attribute` and shows a drain status icon for 1 or 2. | `none` 0 normally; `hp_drain`/`tp_drain` for hazard maps; quake1-4 for tremor maps. | `crates/eostudio-core/src/map.rs:199-207`; `S/Mapcontrol.cpp:884-896`; `S/Effectcontrol.cpp:34-101`; `K/Mapprotection.cpp:164`; `K/TMainForm.cpp:2409-2414` |
| `music_id` | int (EO char) | Client queues music id when it differs/restarts/is silent according to `music_control`; server ignores it. | 0 no music; track id otherwise. | `crates/eostudio-core/src/map.rs:35-45`; `K/Mapprotection.cpp:165,452-477`; `S/Mapcontrol.cpp:883-900` |
| `music_control` | enum: 0 `interrupt_if_different_play_once`, 1 `interrupt_play_once`, 2 `finish_play_once`, 3 `interrupt_if_different_play_repeat`, 4 `interrupt_play_repeat`, 5 `finish_play_repeat`, 6 `interrupt_play_nothing` | Client uses it to decide when to restart/queue music; modes 0/3 change only if different or stopped, 1/4 restart, 2/5 play only into silence, 6 stops. Server ignores it. | 0 or 3 typical for map music. | `crates/eostudio-core/src/map.rs:209-217`; `K/Mapprotection.cpp:165-166,452-484` |
| `ambient_sound_id` | int (EO short) | Client plays this ambient sound from the nearest ambient_source tile (within 25 steps) and fades otherwise; server ignores it. | 0 none; sound id otherwise. | `crates/eostudio-core/src/map.rs:35-45`; `K/Mapprotection.cpp:167,1049-1072`; `S/Mapcontrol.cpp:883-900` |
| `width` | int (stored EO char; client loops `0..=width`) | Server adds 1 when loading and uses `width` for tile arrays and bounds; client uses it inclusively for drawing and bounds. Valid coordinates are 0..=stored width. | Stored 0-252, typically map width minus 1. | `crates/eostudio-core/src/map.rs:35-45`; `crates/eostudio-formats/src/emf.rs:105-109`; `S/Mapcontrol.cpp:879`; `docs/rendering/map.md:78-83`; `docs/validation.md` |
| `height` | int (stored EO char; client loops `0..=height`) | Same as width for rows. | Stored 0-252, typically map height minus 1. | `crates/eostudio-core/src/map.rs:35-45`; `S/Mapcontrol.cpp:880`; `docs/rendering/map.md:78-83`; `docs/validation.md` |
| `fill_tile` | int (EO short) | Client copies this ground graphic id into every cell of its 250x250 ground array before reading explicit ground rows; explicit zero overwrites it to make a hole. Server ignores it. | Ground tile graphic id; 0 leaves unwritten cells empty. | `crates/eostudio-core/src/map.rs:35-45`; `K/Mapprotection.cpp:171,183-188`; `docs/rendering/map.md:70-80` |
| `map_available` | bool (stored char: nonzero) | Client uses it as the minimap setting: false sets `minimap_disabled` and the minimap button reports no map; server ignores it. | true for normal maps; false to disable minimap. | `crates/eostudio-core/src/map.rs:35-48`; `crates/eostudio-formats/src/emf.rs:266-267,453-454`; `K/Mapprotection.cpp:172,189-192,1399-1402`; `K/Sys_mouse.cpp:5184-5208` |
| `can_scroll` | bool (stored char: nonzero) | Client false sets `item_use_restricted`, suppressing Teleport use with a "nothing happened" message; server false sets `no_scroll`, which returns a Teleport scroll unused. | true for normal maps; false for no-teleport maps. | `crates/eostudio-core/src/map.rs:35-48`; `crates/eostudio-formats/src/emf.rs:266-267`; `S/Mapcontrol.cpp:899-900`; `S/Packets.cpp:2720-2725`; `K/Mapprotection.cpp:173,193-196`; `K/Ctrl_inventory.cpp:301-315` |
| `relog_x`, `relog_y` | int 0-252 each | Server places a logging-out player at this tile when both are > 0 and inside the map; arena kills also warp the loser there. Client ignores them. | 0,0 means no relog spot. | `crates/eostudio-core/src/map.rs:35-45`; `S/Mapcontrol.cpp:338-355`; `S/Packets.cpp:268-279`; `S/Packets.cpp:9450-9453` |
| `reserved_header_byte` | int 0-252 | Unused trailing header byte; client reads it as `trailing_header_value` and never uses it; server skips the 46-byte header without reading it. Reserved. | Keep imported value. | `crates/eostudio-core/src/map.rs:51-52`; `crates/eostudio-formats/src/emf.rs:105-109`; `crates/eostudio-formats/src/emf.rs:128`; `K/Mapprotection.cpp:174`; `S/Mapcontrol.cpp:910-911` |

### Map lists and entities

| Field / list item | Type / range | Server and client behaviour | Typical values and interactions | Citations |
|---|---|---|---|---|
| `spawns` (`[[spawns]]`) | list | Server creates one live NPC per `amount` copy at `(x,y)` using the NPC record's stats and boss/child/weakness data; client parses the rows only to set the map's boss flag when any spawned NPC has `boss > 0`. | One row per spawn group; use `amount` for stacks. | `crates/eostudio-core/src/map.rs:57-66`; `S/Mapcontrol.cpp:914-946`; `K/Mapprotection.cpp:198-207`; `docs/rendering/map.md:706-707` |
| `spawns.npc` | ref `npcs` (id) | NPC record id spawned on the server. | Existing NPC id. | `crates/eostudio-core/src/map.rs:57-66`; `S/Mapcontrol.cpp:921-924` |
| `spawns.x`, `spawns.y` | int 0-252 each | Spawn tile; server lets the NPC wander up to 2 tiles from it and respawns there (slow NPCs stand on it). | Inside map bounds. | `crates/eostudio-core/src/map.rs:57-66`; `S/Mapcontrol.cpp:921-922`; `S/Npccontrol.cpp:62-93` |
| `spawns.spawn_type` | int 0-252 | Server maps spawn_type to the NPC's action interval (`act_ticks`): 0/1 -> 1, 2 -> 2, 3 -> 3, 4 -> 6, 5 -> 12, 6 -> 24, 7+ -> 48; values >= 7 behave as 48. Values with act interval >= 24 make the NPC stand at its spawn point. Client ignores it. | 0-7; higher is slower. | `crates/eostudio-core/src/map.rs:57-66`; `S/Npc.cpp:10-30`; `S/Npccontrol.cpp:88-94` |
| `spawns.time` | int 0-64008 (EO short, `s`) | Respawn delay in real seconds after the NPC dies. Original server: compares `spawn_time` with whole real seconds from `Now()` since death and checks every 6th NPC step; after each respawn the next wait is base + random 0-19 s (`S/Npc.cpp:36-40`; `S/Npccontrol.cpp:52-79`). Static NPCs (spawn type 7) use this value as the facing direction (`base_spawn_time % 4`). EOSERV: real seconds; its timer checks once a second and scales by `SpawnRate` (default 100% = 1.0) (`../etheos/src/world.cpp:50-70,462`, [`etheos/config/rates.ini:31-33`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/config/rates.ini#L31-L33)). REOSERV: real seconds; `spawn_npcs` runs once per real second and decrements `spawn_ticks` by one ([`reoserv/src/world/world/tick.rs:58-59`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/world/world/tick.rs#L58-L59), [`reoserv/src/world/mod.rs:1-3`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/world/mod.rs#L1-L3), [`reoserv/src/map/map/events/spawn_npcs.rs:74`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/events/spawn_npcs.rs#L74)). Game client ignores it (`K/Mapprotection.cpp:198-207`). | 5-300 common. | `crates/eostudio-core/src/map.rs:57-66`; `P/maps.toml`; `S/Npc.cpp:36-40`; `S/Npccontrol.cpp:52-94`; `../etheos/src/world.cpp:50-70,462`; [`reoserv/src/world/world/tick.rs:58-59`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/world/world/tick.rs#L58-L59); [`reoserv/src/map/map/events/spawn_npcs.rs:74`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/events/spawn_npcs.rs#L74); `K/Mapprotection.cpp:198-207` |
| `spawns.amount` | int 0-252 | Number of copies the server spawns from this one record at the same tile. Client ignores it. | 1 normally, more for packs. | `crates/eostudio-core/src/map.rs:57-66`; `S/Mapcontrol.cpp:916-923` |
| `doors` (`[[doors]]`) | list | Legacy door-key records: x, y, key. Server stores them in `legacy_door_key_list`; client `AddDoor` uses them for locked-door interaction. | Add a row for a keyed door. | `crates/eostudio-core/src/map.rs:69-75`; `S/Mapcontrol.cpp:948-957`; `K/Mapprotection.cpp:208-218` |
| `doors.x`, `doors.y` | int 0-252 each | Door tile. | Inside map bounds. | `crates/eostudio-core/src/map.rs:69-75`; `S/Mapcontrol.cpp:953-955` |
| `doors.key` | int 0-64008 | Key number required to open the door; 0 means no key. Matched against a Key item's `spec1`. | Key item spec1 value. | `crates/eostudio-core/src/map.rs:69-75`; `S/Mapcontrol.cpp:949-956`; `S/Packets.cpp:2512-2523`; `S/Players.cpp:436-445`; `K/Ctrl_game.cpp:1539-1560` |
| `chests` (`[[chests]]`, EMF items) | list | Chest item spawn rows: x, y, key, chest_slot, item, time, amount. Server groups rows by tile and slot; multiple rows for the same tile+slot become up to four random alternative refills. Client reads only x/y/key from these rows for lock checks; it gets contents from server packets. | One row per chest slot/item. | `crates/eostudio-core/src/map.rs:78-87`; `S/Mapcontrol.cpp:697-758`; `S/Chestcontrol.cpp:32-82`; `K/Mapprotection.cpp:219-229` |
| `chests.x`, `chests.y` | int 0-252 each | Chest tile; server requires the player to stand on or orthogonally adjacent for open/take/add. | Inside map bounds. | `crates/eostudio-core/src/map.rs:78-87`; `S/Packets.cpp:3280-3325`; `S/Packets.cpp:3330-3375`; `K/Ctrl_game.cpp:1505-1536` |
| `chests.key` | int 0-64008 | Required key number; 0 opens for anyone, >0 requires a Key item with matching `spec1`. | Key item spec1 or 0. | `crates/eostudio-core/src/map.rs:78-87`; `S/Mapcontrol.cpp:707`; `S/Packets.cpp:3381-3395`; `S/Players.cpp:436-445` |
| `chests.chest_slot` | int 0-252 | Chest slot index; server groups spawns by slot (up to four alternatives per slot). | 0-4 sequential. | `crates/eostudio-core/src/map.rs:78-87`; `S/Mapcontrol.cpp:708-740`; `S/Packets.cpp:3330-3338` |
| `chests.item` | ref `items` (id) | Item spawned in the chest slot. | Existing item id. | `crates/eostudio-core/src/map.rs:78-87`; `S/Mapcontrol.cpp:710-751` |
| `chests.time` | int 0-64008 (EO short, `periods`) | Refill time in original-server chest periods. The original server decrements the countdown once per chest tick and calls the chest tick every 5000 main timer firings (`S/MainForm.cpp:215-239`; `S/Chestcontrol.cpp:32-53,40-81`), picking one of the slot's rows at random on refill. The timer was requested at 10 ms (50 s per period) but ran at 15.625 ms on the original's Windows hosts ([`eo-verity/docs/server/CONFIG.md`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/docs/server/CONFIG.md) `tick_ms`, `SEMANTICS.md` S-TIMER), so one stored period is 78.125 real seconds; 10 periods are about 13 minutes. EOSERV: real minutes; it loads `time * 60.0` seconds and checks every second (`../etheos/src/map.cpp:51-110,361-365,693`). REOSERV: real minutes; it compares elapsed time with `Duration::try_minutes(spawn_time)` ([`reoserv/src/map/map/events/spawn_items.rs:33-36`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/events/spawn_items.rs#L33-L36)), checked every `chest_spawn_rate` ticks (default 480 = 60 s at 125 ms, [`reoserv/src/settings.rs:446-448`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/settings.rs#L446-L448), [`reoserv/src/world/world/tick.rs:76-78`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/world/world/tick.rs#L76-L78)). Game client ignores it (`K/Mapprotection.cpp:219-228`). | Keep imported values. | `crates/eostudio-core/src/map.rs:78-87`; `P/maps.toml`; `S/MainForm.cpp:220,238-239`; `S/Chestcontrol.cpp:32-81`; `../etheos/src/map.cpp:51-110,361-365,693`; [`reoserv/src/map/map/events/spawn_items.rs:33-36`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/map/map/events/spawn_items.rs#L33-L36); `K/Mapprotection.cpp:219-228` |
| `chests.amount` | int 0-16194276 | Stack amount in the slot. | 1-100 typical. | `crates/eostudio-core/src/map.rs:78-87`; `S/Mapcontrol.cpp:715,749`; `S/Chestcontrol.cpp:110-116` |
| `warps` (`[[warps]]`) | list | Warp rows: x, y, destination `{ map, x, y }`, level_required, door. Server marks the tile as a warp and warps players when walking onto it or idling on it; client adds a level gate and minimap marker, and treats a locked warp as a door. | One row per warp tile. | `crates/eostudio-core/src/map.rs:104-124`; `S/Mapcontrol.cpp:1023-1044`; `S/Packets.cpp:8383-8406`; `S/Packets.cpp:10213-10258`; `K/Mapprotection.cpp:273-305` |
| `warps.x`, `warps.y` | int 0-252 each | Warp source tile. | Inside map bounds. | `crates/eostudio-core/src/map.rs:104-124`; `S/Mapcontrol.cpp:1031-1035` |
| `warps.to.map` | ref `maps` (id) | Destination map id. | Existing map id. | `crates/eostudio-core/src/map.rs:104-124`; `S/Mapcontrol.cpp:1034`; `S/Packets.cpp:10216-10225` |
| `warps.to.x`, `warps.to.y` | int 0-252 each | Destination tile. | Inside destination map bounds. | `crates/eostudio-core/src/map.rs:104-124`; `S/Mapcontrol.cpp:1034-1035`; `S/Packets.cpp:10218-10219` |
| `warps.level_required` | int 0-252, level | Minimum player level to use the warp; server rejects lower levels and client warns "not ready - LVL n" while walking/pathing. EMF stores it as a char, so validation caps it at `min(max_level, 252)`. | 0 no requirement; typical 1-100. | `crates/eostudio-core/src/map.rs:104-124`; `S/Packets.cpp:8395-8399`; `S/Packets.cpp:10217-10221`; `K/Ctrl_game.cpp:333-385`; `K/Pathfinder.cpp:239-266` |
| `warps.door` | int 0-64008 | 0 is a normal open warp tile; 1 makes it a passable/door warp with key 0; >1 makes it a locked door needing that key (matched against Key item `spec1`). | 0 normal; 1 door without key; >1 keyed door. | `crates/eostudio-core/src/map.rs:104-124`; `S/Mapcontrol.cpp:1032-1041`; `S/Packets.cpp:8391-8399`; `K/Mapprotection.cpp:287-304` |
| `signs` (`[[signs]]`) | list | Map signs: x, y, title, message (or raw `string_data` + `title_length` fallback). Client stores them, shows no viewport art, and opens a message box on click using the first encoded byte as title length; server ignores signs. | One row per sign. | `crates/eostudio-core/src/map.rs:148-169`; `S/Mapcontrol.cpp:874-1045`; `K/Mapprotection.cpp:435-450`; `K/Sys_mouse.cpp:3253-3275`; `docs/rendering/map.md:692-697` |
| `signs.x`, `signs.y` | int 0-252 each | Sign tile used for click hit-testing and minimap marker. | Inside map bounds. | `crates/eostudio-core/src/map.rs:148-169`; `K/Mapprotection.cpp:697-712`; `docs/rendering/map.md:692-697` |
| `signs.title`, `signs.message` | strings | Split at `title_length` characters; client shows title (default "Sign" if empty) and message in the message box. | Short title and message under 252 bytes total. | `crates/eostudio-core/src/map.rs:148-169`; `crates/eostudio-formats/src/emf.rs:689-715`; `crates/eostudio-formats/src/emf.rs:856-866`; `K/Sys_mouse.cpp:3261-3271` |
| `signs.string_data`, `signs.title_length` | raw fallback strings/int | Used only when the stored `title_length` cannot be split losslessly; preserves exact EMF sign bytes. | Leave as imported for raw signs. | `crates/eostudio-core/src/map.rs:148-169`; `crates/eostudio-formats/src/emf.rs:689-715`; `crates/eostudio-formats/src/emf.rs:849-866` |
| `specs.rows` | list of `{ y, tiles = [[x, spec], ...] }` | Tile-spec rows. Client sets `spec_grid`, `blocked`, `has_tile_spec`, internal tile specs and click markers; server sets tile bits and stores internal tile specs for movement, sitting, banking, chests, spikes, jukebox etc. | Sparse rows, only non-empty cells. | `crates/eostudio-core/src/map.rs:90-100`; `K/Mapprotection.cpp:230-272`; `S/Mapcontrol.cpp:974-1020`; `docs/rendering/map.md:714-753` |
| `specs.tiles` (`x`, `tile_spec`) | `x` 0-252, `tile_spec` enum 0-36 | One tile and its stored spec value; see the tile-spec table below. | Use protocol/stored names; EO Studio stores stored values (1 higher than client internal for 1-36). | `crates/eostudio-core/src/map.rs:90-100`; `crates/eostudio-core/src/map.rs:229-258`; `docs/rendering/map.md:714-720` |

### Tile specs (`TILE_SPECS`, `crates/eostudio-core/src/map.rs:229-258`)

EO Studio and the EMF store the protocol/stored values. The 0.3.29K client
subtracts 1 for its internal `TileSpec` for most values
(`docs/rendering/map.md:714-731`, `K/Mapprotection.cpp:240-269`,
`K/Mapobject.h:40-69`); the server also stores `code - 1` in its live spec
list (`S/Mapcontrol.cpp:980-1018`, `S/Mapobject.h:17-33`). “Unused/reserved”
means no server or client code acts on the stored value beyond storing it.

| Stored | Name (`P` / `map.rs`) | Server behaviour | Client behaviour | Citations |
|---:|---|---|---|---|
| 0 | `wall` | Sets tile bit wall (blocked to players and NPCs). | `blocked=true`, no spec; impassable, no special art. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:986-987`; `K/Mapprotection.cpp:242-246`; `docs/rendering/map.md:722` |
| 1-7 | `chair_down`, `chair_left`, `chair_right`, `chair_up`, `chair_down_right`, `chair_up_left`, `chair_all` | Stored as internal 0-6; chair direction data used when a player sits on a chair (server checks adjacency and facing). | Stores internal spec 0-6, clears object layer; client sends sit request when clicking a chair. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:988-992`; `S/Packets.cpp:8996-9054`; `K/Mapprotection.cpp:247-254`; `K/Ctrl_game.cpp:1447-1459`; `docs/rendering/map.md:723` |
| 8 | `reserved8` (client calls it `door`/MapTileSpec_Door=8) | Stored as internal 7 (door); opens/closes through door logic and key list. | Sets internal `TileSpec_Door=7` and adds a door key 0; click tries to open. | `crates/eostudio-core/src/map.rs:229-258`; `K/Mapobject.h:14`; `K/Mapprotection.cpp:248-253`; `K/Ctrl_game.cpp:1539-1560`; `S/Mapcontrol.cpp:988-992` |
| 9 | `chest` | Adds a chest at the tile; chest key/content comes from chest rows and server packets. | Stores internal `TileSpec_Chest=8`, clears object layer; click hit-tests chest and requests open. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1009-1010`; `K/Mapprotection.cpp:248-251`; `K/Mapprotection.cpp:741-763`; `K/Ctrl_game.cpp:1505-1536` |
| 10-15 | `reserved10`-`reserved15` | Stored as internal 9-14 special tiles; non-wall special tiles (no dedicated gameplay except generic special/blocked movement). | Clears object layer and stores internal spec; reserved/no dedicated effect. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:988-992`; `K/Mapprotection.cpp:248-254`; `docs/rendering/map.md:725` |
| 16 | `bank_vault` | Stored as internal `TileSpec_BankVault=15`; locker take/add/open require standing adjacent to this spec. | Stored internal 15; click hit-tests locker and requests open; minimap bank-vault icon. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:988-992`; `S/Packets.cpp:3616-3620`; `S/Packets.cpp:3674-3678`; `S/Packets.cpp:3718-3722`; `K/Mapprotection.cpp:715-738`; `K/Ctrl_game.cpp:1462-1475` |
| 17 | `npc_boundary` | Stored as internal 16; players walk through it (`GetTileBlock` with ignore-spec true), NPC wandering treats it as blocked (`false`), and item drops are allowed on it. | Only stored in `spec_grid`; no blocked/has_tile_spec branch in loader. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:988-992`; `S/Mapcontrol.cpp:475-500`; `S/Mapcontrol.cpp:590-626`; `S/Packets.cpp:10159`; `S/Npccontrol.cpp:491-503`; `K/Mapprotection.cpp:240-269`; `docs/rendering/map.md:726` |
| 18 | `edge` | Sets wall tile bit (blocked). | `blocked=true`, no spec, minimap edge marker; grid cursor suppressed. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:986-987`; `K/Mapprotection.cpp:255-259`; `docs/rendering/map.md:727` |
| 19 | `fake_wall` | Server stores internal NPC-boundary spec (players pass, NPC wandering blocked); not a wall bit. | Empty branch, not blocked; minimap draws fake-wall marker. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:993-997`; `K/Mapprotection.cpp:260-262`; `K/Gfx_interface.cpp:2815-2817` |
| 20-27 | `board1`-`board8` | Stored as internal 19-26 special tiles; client opens message board number offset. | Clears object layer, stores internal 19-26; click opens board N. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:998-1002`; `K/Mapprotection.cpp:263-267`; `K/Ctrl_game.cpp:1478-1488` |
| 28 | `jukebox` | Stored internal 27 and registers the map with JukeboxControl. | Clears object layer, internal 27; click opens jukebox. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1003-1008`; `K/Mapprotection.cpp:263-267`; `K/Ctrl_game.cpp:1490-1503` |
| 29 | `jump` | Server stores internal NPC-boundary spec (players pass, NPC wandering blocked); no jump logic on server. | Stores internal 28; client plays jump animation when walking on/off jump tiles. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:993-997`; `K/Mapprotection.cpp:268-269`; `K/Ctrl_game.cpp:322,342` |
| 30 | `water` | Server ignores (tile stays open). | Stores internal `TileSpec_Splash=29`; client plays water splash effects/sounds and minimap water dot; no special draw. | `crates/eostudio-core/src/map.rs:229-258`; `K/Mapprotection.cpp:268-269`; `K/Ctrl_game.cpp:234-237`; `K/Gfx_interface.cpp:2818-2820`; `docs/rendering/map.md:737-738` |
| 31 | `reserved31` | Server ignores (tile stays open). | Stores internal spec 30; no dedicated effect. Reserved. | `crates/eostudio-core/src/map.rs:229-258`; `K/Mapprotection.cpp:268-269`; `docs/rendering/map.md:729` |
| 32 | `arena` | Stored internal 31 as arena/countdown spot; arena logic uses map arena state and this spec. | Stores internal `TileSpec_CountdownSpot=31`; minimap arena marker; client uses it for arena spot checks. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1011-1012`; `K/Mapprotection.cpp:268-269`; `K/Mapobject.h:24`; `K/Gfx_interface.cpp:2968-2970` |
| 33 | `ambient_source` | Server ignores it (does not add a spec in the spike branch). | Stores internal `TileSpec_AmbientSource=32`; client uses the nearest one to position map ambient sound. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1013-1017`; `K/Mapprotection.cpp:1049-1072` |
| 34 | `timed_spikes` | Server stores internal 33 and sets map `has_spikes`; EffectControl deals a fifth max HP per second while standing on internal 33/34. | Stores internal `TileSpec_Trap=33`; object layer hidden while trap reveal timer is low; minimap spike dot. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1013-1017`; `S/Effectcontrol.cpp:96-132`; `K/Mapprotection.cpp:268-269`; `K/TMainForm.cpp:1712-1715`; `K/Gfx_interface.cpp:2821-2823` |
| 35 | `spikes` | Server stores internal 34 and sets `has_spikes`; deals damage on step and per second via EffectControl/Walk. | Stores internal 34; visible spike object; minimap spike dot. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1013-1017`; `S/Packets.cpp:10177-10208`; `S/Effectcontrol.cpp:96-132`; `K/Mapprotection.cpp:268-269` |
| 36 | `hidden_spikes` | Server stores internal 35 and sets `has_spikes`; deals step damage via Walk. | Stores internal 35 (`TileSpec_HiddenSpikes`); hides object layer unless a player stands on the tile; minimap spike dot. | `crates/eostudio-core/src/map.rs:229-258`; `S/Mapcontrol.cpp:1013-1017`; `S/Packets.cpp:10177-10208`; `K/Mapprotection.cpp:268-269`; `K/TMainForm.cpp:1716-1717` |

### Graphic layers

`layers` has nine named layers in EMF order: `ground`, `objects`, `overlay`,
`down_wall`, `right_wall`, `roof`, `top`, `shadow`, `overlay2`
(`crates/eostudio-core/src/map.rs:21-31`). Each layer has sparse rows
`{ y, tiles = [[x, graphic], ...], zeros = [x, ...] }`; `zeros` records
explicit ground graphic id 0 cells so byte identity is preserved
(`crates/eostudio-core/src/map.rs:455-464`). The server does not parse the
graphic layers (its map parser stops after warps) and the client reads all nine
in the same order (`S/Mapcontrol.cpp:1021-1045`,
`K/Mapprotection.cpp:308-434`). Values are raw graphic ids; each layer's
client array and resource formula (`g + 100` in its gfx library) are:

| Layer index / name | Client array / library | Resource formula and role | Citations |
|---:|---|---|---|
| 0 `ground` | `ground_tiles`, gfx003 | `g+100`, 4-frame animated if sheet width >= 250; `fill_tile` prefills it, explicit 0 makes a hole | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:308-322` |
| 1 `objects` | `objects`, gfx004 | `g+100`, tall object layer; cleared by tile-spec loader for specs 1-16 and 20-28 | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:323-336` |
| 2 `overlay` | `masks`, gfx005 | `g+100`, keyed colour bitmap overlay | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:337-350` |
| 3 `down_wall` | `walls`, gfx006 | `g+100`, wall layer; open door increments the wall graphic id by 1 | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:351-364` |
| 4 `right_wall` | `walls_next_row`, gfx006 | `g+100`, right wall layer; open door increments by 1 | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:365-378` |
| 5 `roof` | `top_tiles`, gfx007 | `g+100`, roof layer drawn above | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:379-392` |
| 6 `top` | `overlay_tiles`, gfx003 | `g+100`, raised tile layer | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:393-406` |
| 7 `shadow` | `blend_tiles`, gfx022 | `g+100`, drawn at half/blend offset before sprites | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:407-420` |
| 8 `overlay2` | `top_masks`, gfx005 | `g+100`, second overlay layer | `docs/rendering/map.md:36-44`; `K/Mapprotection.cpp:421-434` |

---

## Quests

Quests are not record rows in the 0.3.x schema presets. A project stores each
quest as verbatim `.oqf` (original 0.0.28 grammar) or `.eqf` (EO+ grammar)
source text, identified by its filename number; the source can carry symbolic
references, see [The project format](project.md). The server treats the quest file number as the quest id:
it loads `quests/<id>.txt` for ids 1..max_quests. A quest is usually started
by talking to the NPC whose `behavior_id` equals that quest file number
(`S/Questengine.cpp:60-100`, `S/Packets.cpp:5441-5444`), while other quest NPCs
can carry any behaviour id referenced by quest rules and actions; the id need
not name a quest record.
Inside the source text, header tokens set the quest's fields: `questname` takes
the next token as the quest name and `version` takes the next token as the
version number (`S/Questengine.cpp:384-420`; `S/Quest.h:22-34`). All other
tokens are states, actions and rules in the quest language, not record fields
of the presets (`S/Questengine.cpp:60-100`, `S/Questengine.cpp:271-460`). In
EO Studio quests are edited as text with symbolic references.

## Known differences and quirks

- **Skill master INT and WIS.** The original server stores the WIS requirement at offset 18 and INT at
  20, the reverse of the names in the protocol XML. Deep stores INT at 18 and WIS at 20. Each layout
  binds the right field (`S/Learnvalues.cpp:66-68`, `S/Packets.cpp:5570-5572`,
  `K/Packetproces.cpp:4368-4376`).
- **Map tile type 17 (`npc_boundary`).** The client stores it but does nothing with it
  (`K/Mapprotection.cpp:240-269`). On the server, players can walk there, NPCs can't, and items can be
  dropped (`S/Mapcontrol.cpp:988-992`, `475-500`, `590-626`, `S/Npccontrol.cpp:491-503`).
- **Chest refill time.** The value counts periods of 5,000 server timer ticks
  (`S/MainForm.cpp:215-239`, `S/Chestcontrol.cpp:40-53`), which is 78.125 seconds each. EOSERV and
  REOSERV read the same value as minutes.
- **Item types that only the client knows (5, 7, 8 and 26 to 29).** The 0.3.29K client has windows for
  Transformation, SkillBook, VisualDocument, TitleCertificate, HairTool, Buff and Debuff
  (`K/Itemvalue.h:10-41`, `K/Ctrl_inventory.cpp:192-244`). The original server handles none of them
  (`S/Itemvalue.h:16-39`, `S/Packets.cpp:2559-2772`).
- **Item STR requirement.** The original server reads it one byte too early
  (`S/Itemvalues.cpp:97-99`). EO Studio uses the field the client reads
  (`K/Itemvalues.cpp:185-186`), and the file layout is the same.
- **Fields only in Deep.** `sleep_cost` of inns and the reserved byte of talk don't exist in the
  original files, and drop rates are out of 10,000 instead of 64,000. See [File formats](file-formats.md).
- **Shown but not used by the original server:** item resistances and return damage; the accuracy,
  evade, armor, return damage and stat bonuses of spells; `tp_heal` and `sp_heal`. See
  [Combat](combat.md).
