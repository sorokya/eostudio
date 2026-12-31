# File formats

These are the files EO Studio reads and writes without any setup. How to import them is explained in
[Importing data files](importing.md).

The byte tables below describe the built-in layouts, which are the same for game versions 0.3.x and
0.0.28. If your server uses changed files, you can change the layout in your project's
[schema](schema.md). Import and build follow it.

## Overview

| Data | Original server | EOSERV and etheos | Deep |
|---|---|---|---|
| Items | `pub/dat001.eif` | the same | the same |
| NPCs | `pub/dtn001.enf` | the same | the same |
| Spells | `pub/dsl001.esf` | the same | the same |
| Classes | `pub/dat001.ecf` | the same | the same |
| Shops | `pub/dts001.esf` | `shops.ini` | `pub/serv_shops.epf` |
| Skill masters | `pub/dsm001.emf` | `skills.ini` | `pub/serv_trainers.epf` |
| Drops | `pub/dtd001.edf` | `drops.ini` | `pub/serv_drops.epf` |
| Inns | `pub/din001.eid` | `home.ini` | `pub/serv_inns.epf` |
| NPC talk | `pub/ttd001.etf` | `speech.ini` | `pub/serv_chats.epf` |
| Arenas | `pub/dta001.eaf` | `arenas.ini` | `pub/dta001.eaf` |
| Combat formulas | built into the server | `formulas.ini` | not in the files |
| Maps | `maps/00001.emf` | the same | the same |
| Quests | `quests/00001.txt` | `quests/00001.eqf` | `quests/00001.eqf` |

REOSERV uses the original server's `pub` files, the same maps, and quests like EOSERV. Its arenas are
in `config/Arenas.ron`, see [REOSERV files](#reoserv-files).

A client folder has these:

| Data | File |
|---|---|
| Items, NPCs, spells, classes | `pub/`, the same four files as the server |
| Graphics | `gfx/gfx001.egf` to `gfx/gfx026.egf` |
| Game texts | `data/dat001.edf` to `data/dat012.edf` |
| Help pages | `help/*.ehf` |

EO Studio recognizes files by these names. In map, quest and graphics file names, the number is the
number of the map, quest or library. Capital letters don't matter. `eostudio-cli` expects the folders
shown here, while the Import dialog also finds files elsewhere.

## Numbers and text

Pub files, server files and maps store numbers in their own way. Each byte is one digit in base 253,
lowest digit first, and is stored with 1 added:

| Type | Bytes | Largest value |
|---|---:|---:|
| `char` | 1 | 252 |
| `short` | 2 | 64,008 |
| `three` | 3 | 16,194,276 |
| `int` | 4 | 4,097,152,080 |

The value 1000 as a `short` is 241 + 3 × 253, so the bytes are 242 and 4. A digit that isn't needed
is stored as 254: the value 5 is `06 FE`.

Text is Windows-1252, with one byte per character. Unless a table says otherwise, a length comes
before it and nothing after it.

## Pub files

Items, NPCs, spells and classes start with the same 10 bytes. Records follow until the end of the
file.

| Field | Stored as | Meaning |
|---|---|---|
| magic | 3 letters | `EIF`, `ENF`, `ESF` or `ECF` |
| `checksum_1`, `checksum_2` | 2 × `short` | Changes when the contents change, so clients know to download the file again |
| `record_count` | `short` | Number of records |
| `version` | `char` | File version |

- **Numbers.** Records have no number of their own. The first record is number 1.
- **Several files.** Large tables continue in `dat002.eif`, `dat003.eif` and so on. EO Studio starts a
  new file after 900 records, or 250 for classes. For EOSERV and Deep it always writes one file.
- **Last record.** Many files end with an extra record named `eof`. EO Studio doesn't show it, and
  writes it back when you build.
- **Checksums** stay as they were until you change something in the table.

What the values do in the game is in the [Field reference](fields.md).

### Items (`dat001.eif`)

| Field | Stored as | Meaning |
|---|---|---|
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `graphic_id` | `short` | Graphic |
| `type` | `char` | Type |
| `subtype` | `char` | Subtype |
| `special` | `char` | Special |
| `hp` | `short` | HP |
| `tp` | `short` | TP |
| `min_damage` | `short` | Minimum damage |
| `max_damage` | `short` | Maximum damage |
| `accuracy` | `short` | Accuracy |
| `evade` | `short` | Evade |
| `armor` | `short` | Armor |
| `return_damage` | `char` | Return damage |
| `str` | `char` | STR bonus |
| `intl` | `char` | INT bonus |
| `wis` | `char` | WIS bonus |
| `agi` | `char` | AGI bonus |
| `con` | `char` | CON bonus |
| `cha` | `char` | CHA bonus |
| `light_resistance` | `char` | Light resistance |
| `dark_resistance` | `char` | Dark resistance |
| `earth_resistance` | `char` | Earth resistance |
| `air_resistance` | `char` | Air resistance |
| `water_resistance` | `char` | Water resistance |
| `fire_resistance` | `char` | Fire resistance |
| `spec1` | `three` | Special value |
| `spec2` | `char` | Special 2 |
| `spec3` | `char` | Special 3 |
| `level_requirement` | `short` | Level requirement |
| `class_requirement` | `short` | Class requirement |
| `str_requirement` | `short` | STR requirement |
| `int_requirement` | `short` | INT requirement |
| `wis_requirement` | `short` | WIS requirement |
| `agi_requirement` | `short` | AGI requirement |
| `con_requirement` | `short` | CON requirement |
| `cha_requirement` | `short` | CHA requirement |
| `element` | `char` | Element |
| `element_damage` | `char` | Element damage |
| `weight` | `char` | Weight |
| `reserved_weapon_target_area` | `char` | Reserved (weapon target area) |
| `size` | `char` | Inventory size |

### NPCs (`dtn001.enf`)

| Field | Stored as | Meaning |
|---|---|---|
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `graphic_id` | `short` | Graphic |
| `race` | `char` | Race |
| `boss` | `short` | Boss |
| `child` | `short` | Child |
| `type` | `short` | Type |
| `behavior_id` | `short` | Behavior id |
| `hp` | `three` | HP |
| `tp` | `short` | TP |
| `min_damage` | `short` | Minimum damage |
| `max_damage` | `short` | Maximum damage |
| `accuracy` | `short` | Accuracy |
| `evade` | `short` | Evade |
| `armor` | `short` | Armor |
| `return_damage` | `char` | Return damage |
| `element` | `short` | Element |
| `element_damage` | `short` | Element damage |
| `element_weakness` | `short` | Element weakness |
| `element_weakness_damage` | `short` | Element weakness damage |
| `level` | `char` | Level |
| `experience` | `three` | Experience |

### Spells (`dsl001.esf`)

| Field | Stored as | Meaning |
|---|---|---|
| `name_length` | `char` |  |
| `chant_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `chant` | `chant_length` bytes of text | Chant |
| `icon_id` | `short` | Icon |
| `graphic_id` | `short` | Effect graphic |
| `tp_cost` | `short` | TP cost |
| `sp_cost` | `short` | SP cost |
| `cast_time` | `char` | Cast time |
| `nature` | `char` | Nature |
| `reserved_esf_constant` | `char` | Reserved (ESF constant) |
| `type` | `three` | Type |
| `element` | `char` | Element |
| `element_power` | `short` | Element power |
| `target_restrict` | `char` | Target restriction |
| `target_type` | `char` | Target type |
| `target_time` | `char` | Target time |
| `reserved_skill_range_area` | `char` | Reserved (skill range area) |
| `max_skill_level` | `short` | Maximum skill level |
| `min_damage` | `short` | Minimum damage |
| `max_damage` | `short` | Maximum damage |
| `accuracy` | `short` | Accuracy |
| `evade` | `short` | Evade |
| `armor` | `short` | Armor |
| `return_damage` | `char` | Return damage |
| `hp_heal` | `short` | HP heal |
| `tp_heal` | `short` | TP heal |
| `sp_heal` | `char` | SP heal |
| `str` | `short` | STR bonus |
| `intl` | `short` | INT bonus |
| `wis` | `short` | WIS bonus |
| `agi` | `short` | AGI bonus |
| `con` | `short` | CON bonus |
| `cha` | `short` | CHA bonus |

### Classes (`dat001.ecf`)

| Field | Stored as | Meaning |
|---|---|---|
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `parent_type` | `char` | Parent class |
| `stat_group` | `char` | Stat group |
| `str` | `short` | STR |
| `intl` | `short` | INT |
| `wis` | `short` | WIS |
| `agi` | `short` | AGI |
| `con` | `short` | CON |
| `cha` | `short` | CHA |

## Original server files

These have only 3 letters at the start and then records until the end of the file: no checksum, no
count and no version.

### Shops (`dts001.esf`, starts with `ESF`)

| Field | Stored as | Meaning |
|---|---|---|
| `behavior_id` | `short` | Behavior id |
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `min_level` | `char` | Minimum level |
| `max_level` | `char` | Maximum level |
| `class_requirement` | `char` | Class |
| `trades_count` | `short` |  |
| `crafts_count` | `char` |  |
| `trades` | repeated `trades_count` times | Trades |
| `trades.item_id` | `short` | Item |
| `trades.buy_price` | `three` | Player buys |
| `trades.sell_price` | `three` | Player sells |
| `trades.max_amount` | `char` | Maximum amount |
| `crafts` | repeated `crafts_count` times | Crafts |
| `crafts.item_id` | `short` | Crafted item |
| `crafts.ingredients` | repeated 4 times | Ingredients |
| `crafts.ingredients.item_id` | `short` | Ingredient |
| `crafts.ingredients.amount` | `char` | Amount |

### Skill masters (`dsm001.emf`, starts with `EMF`)

This is not a map, although it has the same ending and the same first letters.

| Field | Stored as | Meaning |
|---|---|---|
| `behavior_id` | `short` | Behavior id |
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `min_level` | `char` | Minimum level |
| `max_level` | `char` | Maximum level |
| `class_requirement` | `char` | Class |
| `skills_count` | `short` |  |
| `skills` | repeated `skills_count` times | Skills |
| `skills.skill_id` | `short` | Spell |
| `skills.level_requirement` | `char` | Level requirement |
| `skills.class_requirement` | `char` | Class requirement |
| `skills.price` | `int` | Price |
| `skills.skill_requirements` | 4 × `short` | Required spells |
| `skills.str_requirement` | `short` | STR requirement |
| `skills.wis_requirement` | `short` | WIS requirement |
| `skills.int_requirement` | `short` | INT requirement |
| `skills.agi_requirement` | `short` | AGI requirement |
| `skills.con_requirement` | `short` | CON requirement |
| `skills.cha_requirement` | `short` | CHA requirement |

### Drops (`dtd001.edf`, starts with `EDF`)

| Field | Stored as | Meaning |
|---|---|---|
| `npc_id` | `short` | NPC |
| `drops_count` | `short` |  |
| `drops` | repeated `drops_count` times | Drops |
| `drops.item_id` | `short` | Item |
| `drops.min_amount` | `three` | Minimum amount |
| `drops.max_amount` | `three` | Maximum amount |
| `drops.rate` | `short` | Rate |

`rate` is out of 64,000. The server rolls once for the whole list, so the rates of a list
should not add up to more than 64,000.

### Inns (`din001.eid`, starts with `EID`)

| Field | Stored as | Meaning |
|---|---|---|
| `behavior_id` | `short` | Behavior id |
| `name_length` | `char` |  |
| `name` | `name_length` bytes of text | Name |
| `spawn_map` | `short` | Spawn map |
| `spawn_x` | `char` | Spawn X |
| `spawn_y` | `char` | Spawn Y |
| `sleep_map` | `short` | Sleep map |
| `sleep_x` | `char` | Sleep X |
| `sleep_y` | `char` | Sleep Y |
| `alternate_spawn_level` | `char` | Alternate spawn level |
| `alternate_spawn_map` | `short` | Alternate spawn map |
| `alternate_spawn_x` | `char` | Alternate spawn X |
| `alternate_spawn_y` | `char` | Alternate spawn Y |
| `questions` | repeated 3 times | Questions |
| `questions.question` | `char` length, then text | Question |
| `questions.answer` | `char` length, then text | Answer |

### NPC talk (`ttd001.etf`, starts with `ETF`)

| Field | Stored as | Meaning |
|---|---|---|
| `npc_id` | `short` | NPC |
| `rate` | `char` | Talk rate |
| `messages_count` | `char` |  |
| `messages` | repeated `messages_count` times | Messages |
| `messages.message` | `char` length, then text | Message |

### Arenas (`dta001.eaf`, starts with `EAF`)

The original server has its five arenas in the program. The rebuilt server in eo-verity reads this
file instead [if there is one](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/server/src/arenas/ArenaFile.h).
Building writes it only when the project has arenas or the file was imported.

| Field | Stored as | Meaning |
|---|---|---|
| `map` | `short` | Map |
| `enabled` | `char` | 1 if the arena is in use |
| `time` | `char` | Time between rounds, in steps of 1.5625 seconds |
| `fighters` | `char` | A round waits while this many players are still fighting |
| `places_count` | `char` |  |
| `places` | repeated `places_count` times | Places |
| `places.from_x`, `places.from_y` | `char` each | Tile where the player waits |
| `places.to_x`, `places.to_y` | `char` each | Tile in the arena |

## Deep server files

Deep files start with the same 10 bytes as pub files. The records are like those of the original
server, with these differences:

| File | Starts with | Differences |
|---|---|---|
| `serv_shops.epf` | `ESF` | `min_level` and `max_level` are `short` |
| `serv_trainers.epf` | `ETF` | `min_level`, `max_level` and each skill's `level_requirement` are `short`; `price` is `three`; `int_requirement` comes before `wis_requirement` |
| `serv_drops.epf` | `EDF` | `rate` is out of 10,000 |
| `serv_inns.epf` | `EID` | `sleep_cost` (`three`) follows the name; the sleep place comes before the spawn place; `alternate_spawn_level` is `short`; a `char` with the number of questions comes before them |
| `serv_chats.epf` | `ETF` | An unused `char` follows `npc_id` |

## EOSERV files

These are text files with one `key = value` on each line. Lines that start with `#` are comments.
When you build, EO Studio writes the files anew, so comments in the imported files are not kept. The
links lead to the files that come with etheos, with the full rules in their comments. `arenas.ini` is
written only when the project has at least one arena or the file was imported, so a project without
arenas does not replace a server's arena file with an empty one.

`Version = 2` at the top of `shops.ini`, `skills.ini` and `home.ini` means that the number of a shop,
skill master or inn is the NPC's behavior id. With version 1, it is the NPC's own number.

| File | Lines |
|---|---|
| [`shops.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/shops.ini) | `1.name = Potion Shop`<br>`1.trade = item, buy price, sell price, …`<br>`1.craft = item, ingredient, amount, …` with four ingredients per item |
| [`skills.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/skills.ini) | `1.name = Wise Man`<br>`1.learn = spell, price, level, class, spell 1–4, STR, INT, WIS, AGI, CON, CHA, …` |
| [`drops.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/drops.ini) | `1 = item, lowest amount, highest amount, percent, …`, where `1` is the NPC |
| [`home.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/home.ini) | `aeven.name`, `aeven.location = map, x, y`, `aeven.sleep = map, x, y`, `aeven.innkeeper`, and `question1` to `question3` with `answer1` to `answer3` |
| [`speech.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/speech.ini) | `1.chance = 10%`, `1.frequency = 60s`, `1.speech.1 = Hello!`, where `1` is the NPC |
| [`arenas.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/arenas.ini) | `46.enabled = yes`, `46.time = 60` in seconds, `46.block = 4`, `46.spawns = from x, from y, to x, to y, …`, where `46` is the map |
| [`formulas.ini`](https://github.com/ethanmoffat/etheos/blob/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/data/formulas.ini) | `hp`, `tp`, `sp`, `weight`, `hit_rate`, `damage` and the class formulas |

Everything in [`config`](https://github.com/ethanmoffat/etheos/tree/d6b6395d5ae28e1b20cd72f33fbf23ba921e7919/config) is not imported as data.

## REOSERV files

Building for REOSERV writes a folder that you copy over your REOSERV folder:

| Folder | Files |
|---|---|
| `data/pub` | The original server's files, see [Pub files](#pub-files) and [Original server files](#original-server-files) |
| `data/maps` | `00001.emf` and so on |
| `data/quests` | `00001.eqf` and so on, in EO+ |
| `config` | [`Arenas.ron`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/config/Arenas.ron) |

Each arena in `Arenas.ron` has a `map`, a `rate` (the time between rounds in seconds), a `block` (how many
fighters a round waits for) and `spawns` with `from` and `to` tiles. EO Studio also imports
`Arenas.local.ron` and the older `arenas.toml`. Building writes a new `Arenas.ron` only when the
project has at least one arena (even if all are disabled and left out) or the file was imported.

## Maps

All servers and the client use the same map files. A map starts with this header:

| Field | Stored as | Meaning |
|---|---|---|
| magic | 3 letters | `EMF` |
| `rid` | 2 × `short` | Changes when the map changes |
| `name` | 24 bytes | Scrambled name, filled up with `FF` |
| `type` | `char` | 0 normal, 3 player killing allowed |
| `timed_effect` | `char` | HP drain, TP drain or an earthquake |
| `music.id`, `music.control` | 2 × `char` | Background music and how it plays |
| `ambient_sound_id` | `short` | Background sound |
| `width`, `height` | 2 × `char` | Highest tile number, so 19 means 20 tiles |
| `fill_tile` | `short` | Ground picture where a map has no ground tile |
| `map_available` | `char` | Whether players can open the minimap |
| `can_scroll` | `char` | Whether players can teleport here |
| `relog_x`, `relog_y` | 2 × `char` | Where players who log out here come back; 0 for where they were |
| `reserved_header_byte` | `char` | Not used |

These parts follow in this order. Each starts with a `char` that says how many entries it has.

| Part | Each entry |
|---|---|
| NPC spawns | `x` `char`, `y` `char`, NPC `short`, spawn type `char`, time `short`, amount `char` |
| Old door keys | `x` `char`, `y` `char`, key `short` |
| Item spawns | `x` `char`, `y` `char`, key `short`, chest slot `char`, item `short`, time `short`, amount `three` |
| Tile specs | rows of: `x` `char`, spec `char` |
| Warps | rows of: `x` `char`, map `short`, map x `char`, map y `char`, level `char`, door `short` |
| Nine picture layers: ground, objects, overlay, down wall, right wall, roof, top, shadow, overlay 2 | rows of: `x` `char`, picture `short` |
| Signs | `x` `char`, `y` `char`, text length plus one `short`, scrambled text, title length `char` |

A row is `y` as a `char`, the number of tiles as a `char`, and then the tiles. Rows and tiles without
anything on them are left out.

Some maps have leftover bytes behind the end of their name, from an old map editor's password. No
program reads them, and EO Studio replaces them with `FF`. That is the only change in a map that is
imported and built again.

## Quests

Quests are text files. EO Studio reads two languages and can translate original quests to EO+:

- **Original** (`.txt`, or `.oqf` in a project), the language of the 0.0.28 server
- **EO+** (`.eqf`), used by EOSERV, etheos and Deep

## Client files

### Graphics (`gfxNNN.egf`)

An EGF file is a Windows library (DLL) that holds only bitmaps. Pictures have 16, 24 or 32 bits
per pixel, and are found by number. EO Studio reads the bitmaps and writes a new, minimal file when
you build. The pictures and their numbers stay the same, but the file is not the same byte for byte.
Details are in [EGF files](egf.md).

| File | Contents | File | Contents |
|---|---|---|---|
| `gfx001` | Menu Interface | `gfx014` | Female Armor |
| `gfx002` | Game Interface | `gfx015` | Male Hats |
| `gfx003` | Map Tiles | `gfx016` | Female Hats |
| `gfx004` | Map Objects | `gfx017` | Male Weapons |
| `gfx005` | Map Masks | `gfx018` | Female Weapons |
| `gfx006` | Map Walls | `gfx019` | Male Shields |
| `gfx007` | Map Tops | `gfx020` | Female Shields |
| `gfx008` | Character Bodies | `gfx021` | NPCs |
| `gfx009` | Male Hair | `gfx022` | Shadows |
| `gfx010` | Female Hair | `gfx023` | Map Items |
| `gfx011` | Male Boots | `gfx024` | Effects |
| `gfx012` | Female Boots | `gfx025` | Spell Icons |
| `gfx013` | Male Armor | `gfx026` | Visual Documents |

### Game texts (`datNNN.edf`)

Text files with one entry per line. Most are scrambled, and EO Studio takes care of that.

| File | Contents | Scrambled |
|---|---|---|
| `dat001` | Credits | no |
| `dat002` | Check value for the credits, made by EO Studio | no |
| `dat003` | Bad word list, separated by `:` | the whole file |
| `dat004` | Song names | each line |
| `dat005`, `dat007`, `dat009`, `dat011` | Message boxes in English, Dutch, Swedish and Portuguese: a title and a text for each | each line |
| `dat006`, `dat008`, `dat010`, `dat012` | Labels and status messages in the same languages | each line |

### Help pages (`*.ehf`)

Text files in which a line can start with a tag: `<title>`, `<bold>`, `<normal>`, `<newline>` or
`<link page>`. Adding `noicon` to `normal` or `link` hides the icon.

## Moving between formats

Importing and building in the same format gives back the same files, apart from the graphics files
and map names mentioned above. Between different formats, some things have no equal. The build
report and the import report list every case. The common ones are:

| From and to | What changes |
|---|---|
| Any to EOSERV | Shops and skill masters lose their level limits. Shops lose the highest amount per item, because EOSERV has one setting for all shops. |
| EOSERV to a project | The highest amount per shop item is filled in with EOSERV's default. Homes chosen by level or race in `home.ini`, and `frequency` in `speech.ini`, are not carried over. |
| Drops to EOSERV or Deep | Chances are converted and may be rounded very slightly. |
| Original quests to EO+ | States whose names EO+ doesn't allow are renamed, for example `Test3-2` to `Test3_2`. |
| Arenas to EOSERV or REOSERV | The time between rounds is rounded to whole seconds. REOSERV has no switch for arenas, so disabled ones are left out. |
| Combat formulas to EOSERV | Rounding and random numbers work a little differently. |

## Files that EO Studio doesn't edit

Sounds (`sfx`), music (`mfx`, `jbox`), programs, settings and the original server's `dbb001.ebf`
and `dvf001.evf` have no editor. Import does not copy them; it reports them as not imported. A
client build contains only the files EO Studio edits, so copy the result over a complete client.

## For developers

- [eo-protocol](https://github.com/Cirras/eo-protocol): the pub files and the network protocol as XML, with an
  explanation of [how numbers and texts are encoded](https://github.com/Cirras/eo-protocol/blob/7fe75e651e11ef04ff5b6aca37c34c8d5517e9eb/docs/encoding.md)
- [REOSERV documentation](https://reoserv.net/docs/pubs): which pub, [map](https://reoserv.net/docs/maps) and
  [quest](https://reoserv.net/docs/quests) files REOSERV reads
- [EOSERV_IMPORT.md](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/docs/server/EOSERV_IMPORT.md) in eo-verity: how EOSERV's files compare with the original ones
- [Record schemas](schema.md): how layouts are described, and how to change them
- [The project format](project.md): how a project is stored on disk
- [GUI export format](gui/format.md): the client's windows as JSON or XML
