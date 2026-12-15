# M0.4 / M0.5 survey report

Survey of the unpacked 0.0.28 test data (`target/testdata/server`, 337 files; `target/testdata/client`, 301 files),
run with `cargo run -p eostudio-cli -- survey target/testdata/server target/testdata/client`.

The byte-level loops live in `eostudio-formats` (`vanilla`, `edf`, `ehf`, `survey`) and `eostudio-egf`
(`inspect`); all take byte slices or `(relative path, bytes)` lists and return values. File walking is in
`eostudio-cli`. Every "byte-identical" column below means: parse with the stated reader, serialize the parsed
value again, compare with the original bytes. "First diff" shows the first differing offset and a window of up to
16 bytes before and 16 bytes after it (windows near offset 0 are clamped at 0).

Sources used throughout: `eolib 3.4.0`
(`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/eolib-3.4.0/eo-protocol/xml/...`), the original loader
code in `../eo-verity/server/src/game/`, the 0.0.28 client in `../eo-verity/client/game/`, the 0.3.29K client in
`../eo-verity/client/game-0.3.29k/`, and `../eo-verity/docs/server/EOSERV_IMPORT.md` §4–5.

## Server pubs (client-shared)

The 0.0.28 test data contains one part of each table (no `dat002.eif` etc. parts were present). All four headers
carry the eolib type's `rid` checksum, a `total_*_count` equal to the parsed record count, and no trailing `eof`
record.

| File | eolib type | Records | Header count | Bytes | Byte-identical | First diff / cause |
|---|---|---:|---:|---:|---|---|
| `pub/dat001.ecf` | `Ecf` | 8 | 8 | 188 | yes | — |
| `pub/dat001.eif` | `Eif` | 491 | 491 | 34339 | no | `0x38d1`: unnamed `weapon_target_area` char |
| `pub/dsl001.esf` | `Esf` | 32 | 32 | 2346 | no | `0x103`: unnamed constant char |
| `pub/dtn001.enf` | `Enf` | 303 | 303 | 14900 | yes | — |

There are no parse failures and no serialize errors. The two failures are eolib schema losses, not string
encoding problems:

- **EIF `weapon_target_area`.** eolib's `EifRecord` has an unnamed `<field type="char">0</field>` for the byte
  the official editor calls "Weapon Target Area" (`eolib .../xml/pub/protocol.xml:141-142`). The generated
  deserializer discards it and the serializer always writes 0. The original reads it as `weapon_target_area`
  (`Itemvalues.cpp:82-105`, last two fields of the call at line 103). In the server EIF, **287 of 491** items
  carry 100 (`0x65`, EO-encoded as byte `0x65` = value 100) there; in the client EIF **280 of 484** do. The first
  difference is record 205, `Aura Staff`, at the last-but-one byte of the 58-byte fixed record; the same split
  exists in the client pub at `0x38cf`.
  ```
  pub/dat001.eif first diff at 0x38d1 (window 0x38c1):
    orig        fe 01 fe 01 fe 01 fe 01 fe 01 fe 01 fe 01 01 03 65 03 0e 46 6f 72 72 65 73 74 20 53 74 61 66 66
    reserialized fe 01 fe 01 fe 01 fe 01 fe 01 fe 01 fe 01 01 03 01 03 0e 46 6f 72 72 65 73 74 20 53 74 61 66 66
  ```
- **ESF `esf_constant`.** eolib's `EsfRecord` has an unnamed constant `<field type="char">1</field>` documented
  as "Always a 1" (`eolib .../xml/pub/protocol.xml:272-273`) and hardcodes 1 on write. The original reads this byte
  as `esf_constant` (`Skillvalues.cpp:79-94`, parameter at `Skillvalues.cpp:112-117`). In the 32-spell file,
  `esf_constant` is 0 on **21** spells and 1 on 11 (items 1, 2, 3, 6, 7, 8, 11, 13, 18, 20, 22 have 1). The first
  zero is spell 4, `Small Fire`, at `0x103` (`0x01` decoded 0 vs eolib's `0x02` decoded 1). The other unnamed
  field, `skill_range_area` (`protocol.xml:281-282`), is 0 in all 32 spells, matching eolib's hardcoded 0.
  ```
  pub/dsl001.esf first diff at 0x103 (window 0xf3):
    orig       6c 20 66 69 72 65 05 fe 02 fe 02 fe 03 fe 03 01 01 02 fe fe 01 01 fe 03 01 01 01 01 fe 02 fe 06
    reserialized 6c 20 66 69 72 65 05 fe 02 fe 02 fe 03 fe 03 01 02 02 fe fe 01 01 fe 03 01 01 01 01 fe 02 fe 06
  ```

### Field semantics against the original loaders

| File / eolib type | Original loader | Findings |
|---|---|---|
| EIF / `Eif` | `Itemvalues.cpp:45-110`, `AddItem` at `121-140` | Record layout matches (name + 58 bytes). eolib names `spec1`/`spec2`/`spec3` where the original uses `spec_value`/`spec2`/`spec3`; `intl` matches the original's parameter name. **STR requirement off-by-one:** the original reads `str_requirement` at `name_end + 41` for 2 bytes (`Itemvalues.cpp:98`) instead of `name_end + 42`; that byte is the top byte of `class_requirement` followed by the low byte of the real `str_requirement`, and the real high byte is skipped. `int_requirement` onwards (`+44`, `+46`, ...) are back on the correct offsets. eolib reads the declared, correctly aligned `str_requirement` (`protocol.xml:131-137`). EOSERV_IMPORT §4.2 notes the same behaviour. `weapon_target_area` is lost by eolib as above. |
| ENF / `Enf` | `Npcvalues.cpp:32-108`, `AddNpc` at `289-323` | Layout matches (name + 39 bytes). eolib models `boss` and `child` as `bool:short` (`protocol.xml:184-185`), writing 1/0 only; the original keeps the `short` values. All testdata values are 0/1 so the file round-trips; the model should still preserve/validate non-0/1 rather than silently collapsing them. The original clamps `hp < 1` to 1 in memory (`Npcvalues.cpp:317-318`). `hp` is `three`, `experience` is `three`; enums preserve unrecognised numeric variants in eolib. |
| ESF / `Esf` | `Skillvalues.cpp:25-110`, `AddRecord` at `112-145` | Layout matches (name + chant + 51 bytes). eolib calls the skill kind `type` (`SkillType`) and the original `skill_type`; eolib's `nature`, `target_restrict`, `target_type`, `element_power`, `max_skill_level` etc. match. `esf_constant` and `skill_range_area` are unnamed/hardcoded in eolib as above. |
| ECF / `Ecf` | `Classvalues.cpp:27-96`, `AddClass` at `98-111` | Layout matches (name + 14 bytes). eolib `parent_type`, `stat_group`, `str`, `intl`, `wis`, `agi`, `con`, `cha` match the original loader. Byte-identical. |

## Server-side pubs

All five test data files round-trip byte-identically through the eolib server pub types. No file has trailing
padding or an `eof` record.

| File | eolib type | Records | Bytes | Byte-identical | First diff |
|---|---|---:|---:|---|---|
| `pub/din001.eid` | `InnFile` | 6 | 1027 | yes | — |
| `pub/dsm001.emf` | `SkillMasterFile` | 4 | 404 | yes | — |
| `pub/dtd001.edf` | `DropFile` | 114 NPC drop lists | 3119 | yes | — |
| `pub/dts001.esf` | `ShopFile` | 41 | 4858 | yes | — |
| `pub/ttd001.etf` | `TalkFile` | 85 | 7322 | yes | — |

Note that `pub/dsl001.esf` is the spell pub (`Skillvalues.cpp:25-110`) while `pub/dts001.esf` is the shop pub
(`Shopvalues.cpp:24-87`); the names differ only in the middle letter.

| File / eolib type | Original loader | Findings |
|---|---|---|
| Drops / `DropFile` | `Npcvalues.cpp:110-153` | `DropNpcRecord` `npc_id` + `drops_count`, then 10-byte drops (`item_id` short, `min_amount` three, `max_amount` three, `rate` short). Matches. The original rolls `random(64000)` against the summed rates (`Npcvalues.cpp:256-280`); EOSERV `percent × 640` conversion is in EOSERV_IMPORT §5. The original loops `while (data.Length() > 3)`; eolib loops while `remaining() > 0` — same here because the file is exact. |
| Inns / `InnFile` | `Innvalues.cpp:22-86` | `InnRecord.behavior_id` is the original's `id` (line 50). Name, spawn/sleep map/x/y, alternate-spawn level/map/x/y, then 3 question/answer pairs match lines 50-75. Byte-identical. |
| Skill masters / `SkillMasterFile` | `Learnvalues.cpp:23-81`, `AddSkill` at `83-91` | `SkillMasterRecord.behavior_id` is the original's `id` (line 51). `skill_id`, `level_requirement`, `class_requirement`, 4-byte `price`, four `skill_requirements` shorts and six stat-requirement shorts are 28 bytes per skill (`Learnvalues.cpp:61-69`). `price` is an `int` (4 bytes) in both. Byte-identical. |
| Shops / `ShopFile` | `Shopvalues.cpp:24-87`, `AddTrade` at `89-100` | `behavior_id`, name, min/max level, class requirement, `trades_count` short, `crafts_count` char; trades are 9 bytes (`item_id` short, buy/sell `three`, `max_amount` char), crafts are 14 bytes (item short + 4 × (item short, amount char)). Matches lines 52-75. Byte-identical. |
| Talk / `TalkFile` | `Npcvalues.cpp:159-205` | `npc_id` short, `rate` char, message count char, then count × (length char + text). Matches lines 176-190. Byte-identical. |

## Maps

The `maps/` directory has **289** files: **282 numeric `NNNNN.emf`** files and **7 non-numeric variants** reported
separately below. All 282 numeric maps parse and serialize without error. **275 are byte-identical; 7 differ**, all
at the start of the 24-byte map name field (offset `0x7`).

Aggregate counts over the 282 numeric maps: **1467** NPC spawns, **230** item spawns, **1469** warp rows, **130**
signs (on 45 maps), **3** legacy door keys, **8789** tilespec rows. The header's unused byte at offset 45
(`Mapcontrol.cpp:874-960`; eolib `map/protocol.xml:162-180`) is 0 in every file.

The 46-byte map header is `EMF` + 2-short `rid` + 24-byte encoded/padded name + the fixed header fields, followed
by spawns, door keys, chests/items, tilespec rows, warp rows, 9 graphic layers and signs. `Mapcontrol.cpp:874-1045` covers the
header/spawns/items/tilespecs/warps; eolib's `map/protocol.xml` also covers the 9 layers and signs, and signs
round-trip in all 45 signed maps (eolib `MapSign` has `coords`, length-prefixed `string_data` and the trailing
`title_length` char; `map/protocol.xml:109-115`).

The 7 differing maps all have bytes after the map name's `0xFF` terminator in the encoded name field that are then
discarded and replaced with `0xFF` padding by eolib (the original name field is `encoded_string` length 24 with
`0xFF` padding; `map/protocol.xml:166`). Decoded names are: `00018` Sewers, `00031` Void, `00032` Void zone,
`00035`/`00036` Somewhere, `00044`/`00045` empty. The non-`0xFF` garbage is the same `64 2a 59 38 68 36 61 39` in
all seven.

| Map | Size | Entities (npcs/items/warps/signs) | First diff | Original window (`0x0..0x17`) | Reserialized window |
|---|---:|---|---|---|---|
| `maps/00018.emf` | 21043 | 14/14/7/3 | `0x7` | `45 4d 46 9e c2 c8 a6 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff ff` | `45 4d 46 9e c2 c8 a6 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff` |
| `maps/00031.emf` | 1639 | 0/0/25/0 | `0x7` | `45 4d 46 64 cf 2f 42 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff ff` | `45 4d 46 64 cf 2f 42 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff` |
| `maps/00032.emf` | 279 | 0/0/2/0 | `0x7` | `45 4d 46 7e d8 87 91 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff 3a` | `45 4d 46 7e d8 87 91 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 3a` |
| `maps/00035.emf` | 723 | 0/0/8/0 | `0x7` | `45 4d 46 75 a7 0d 3a 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff 3a` | `45 4d 46 75 a7 0d 3a ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 3a` |
| `maps/00036.emf` | 723 | 0/0/8/0 | `0x7` | `45 4d 46 2a 40 b0 b0 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff 3a` | `45 4d 46 2a 40 b0 b0 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 3a` |
| `maps/00044.emf` | 1935 | 0/0/25/0 | `0x7` | `45 4d 46 f9 12 4d b1 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff ff` | `45 4d 46 f9 12 4d b1 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff` |
| `maps/00045.emf` | 792 | 0/0/3/0 | `0x7` | `45 4d 46 dc 48 4b 6e 64 2a 59 38 68 36 61 39 ff ff ff ff ff ff ff ff` | `45 4d 46 dc 48 4b 6e ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff` |

**Non-numeric map variants (7, not parsed):** `maps/00005c.emf`, `maps/00005ch.emf`, `maps/00005christmas.emf`,
`maps/00005e.emf`, `maps/00005h.emf`, `maps/00005s.emf`, `maps/00136bb.emf`.

## Unhandled server files

**39 files** are not handled by the Vanilla pub/map survey (in addition to the 7 non-numeric map variants above,
which are kept separate as passthrough/variant files per DESIGN.md §12):

- `pub/dbb001.ebf` (message boards)
- `pub/dvf001.evf` (visual documents)
- **36** `quests/*.txt` files (`00001`, `00002`, `00004`, `00005`, `00010`, `00015`, `00017`, `00020`, `00021`,
  `00023`, `00025`, `00026`, `00027`, `00028`, `00029`, `00030`, `00031`, `00032`, `00033`, `00034`, `00035`,
  `00036`, `00037`, `00038`, `00039`, `00040`, `00041`, `00043`, `00044`, `00045`, `00046`, `00048`, `00049`,
  `00050`, `00051`, `00056`)
- `quests/tobeusedinhauntedhouse.txt2` (non-`.txt` quest-looking file)

There are 337 files in the server test data in total: 4 pubs + 5 server pubs + 282 numeric maps + 7 non-numeric maps
+ 39 unhandled = 337.

## Client pubs

| File | eolib type | Records | Header count | Bytes | Byte-identical | First diff / cause |
|---|---|---:|---:|---:|---|---|
| `pub/dat001.ecf` | `Ecf` | 8 | 8 | 188 | yes | — |
| `pub/dat001.eif` | `Eif` | 484 | 484 | 33832 | no | `0x38cf`: EIF unnamed `weapon_target_area` char (280 items have 100) |
| `pub/dsl001.esf` | `Esf` | 32 | 32 | 2346 | no | `0x103`: ESF unnamed constant char (21 spells have 0) |
| `pub/dtn001.enf` | `Enf` | 256 | 256 | 12349 | yes | — |

The same eolib losses as on the server apply; the client ESF failure has the identical `0x103` context. No
parse failures.

| Client pub | Client bytes | Server bytes | Byte-identical to server | First difference |
|---|---:|---:|---|---|
| `pub/dat001.ecf` | 188 | 188 | yes | — |
| `pub/dat001.eif` | 33832 | 34339 | no | `0x3` (`rid` differs); header count `0x7` differs (484 vs 491); first record-byte difference at `0x10c1` — the server file is not a simple suffix extension of the client file |
| `pub/dsl001.esf` | 2346 | 2346 | yes | — |
| `pub/dtn001.enf` | 12349 | 14900 | no | `0x3` (`rid` differs); header count `0x7` differs (256 vs 303); first record-byte difference at `0x514` |

The server and client `dat001.eif`/`dtn001.enf` share the pub magic but have different `rid` signatures, different
record counts, and different record data. `dat001.ecf` and `dsl001.esf` are byte-identical between the two
folders.

## EDF

### Format

File number meanings are in `../eo-verity/client/game/Datafile.h:4-19`:

| File | Holds | Encoding / decoding | Lines | Trailing CRLF | Round-trip | Sample first line |
|---|---|---|---:|---|---|---|
| `data/dat001.edf` | Credits | plain CP1252 TStringList lines, no scramble (`Ctrl_credits.cpp:59-139`) | 28 | no | yes | `Endless Online` |
| `data/dat002.edf` | Credits check (`DAT001.ID{...}`) | plain CP1252 text (`Ctrl_credits.cpp:141-180`) | 1 | no | yes | `DAT001.ID{614641:145:38:4284}` |
| `data/dat003.edf` | Word filter | whole-file `UnscrambleBytes(26)`, then `:`-separated tokens (`Packetcontrols.cpp:51-79`) | 1 | no | yes | `arse:anus:asshole:ass hole:assface:...` |
| `data/dat004.edf` | Song names | per-line `UnscrambleString(7)` (`Stringunit.cpp:106-122`) | 20 | yes | yes | `Endless theme` |
| `data/dat005.edf` | English dialog texts (title/body pairs) | per-line `UnscrambleString(7)` (`Stringunit.cpp:67-86`) | 276 | yes | yes | `Server busy` |
| `data/dat006.edf` | English UI texts | per-line `UnscrambleString(7)` (`Stringunit.cpp:88-104`) | 434 | yes | yes | `Exit game and go back to menu` |
| `data/dat007.edf` | Dutch dialog texts | per-line `UnscrambleString(7)` | 276 | yes | yes | `Server bezet` |
| `data/dat008.edf` | Dutch UI texts | per-line `UnscrambleString(7)` | 434 | yes | yes | `Spel verlaten en terug naar menu` |
| `data/dat009.edf` | Swedish dialog texts | per-line `UnscrambleString(7)` | 276 | yes | yes | `Servern upptagen` |
| `data/dat010.edf` | Swedish UI texts | per-line `UnscrambleString(7)` | 434 | yes | yes | `Stänga av spelet och gå tillbaka till menyn` |
| `data/dat011.edf` | Portuguese dialog texts | per-line `UnscrambleString(7)` | 276 | yes | yes | `Servidor ocupado` |
| `data/dat012.edf` | Portuguese UI texts | per-line `UnscrambleString(7)` | 434 | yes | yes | `Sair do jogo e voltar ao menu` |

`dat013.edf` (`DataFile_Captcha`) is not present in the 0.0.28 test data and is not mapped in our module.
The text is Windows-1252; files 7, 9, 10, 11 and 12 contain high-bit-packet bytes (e.g. `0xE4`, `0xE5`, `0xF6`,
`0xFC`, `0xE1`), while 1–6 are ASCII. All CRLF line breaks are `0x0D 0x0A`; `dat001`, `dat002` and `dat003` have
no trailing CRLF, while `dat004`–`dat012` do.

The scramble is the inverse of `Stringunit.cpp:229-280` (`UnscrambleString`) and is exactly
`Packetcontrols.cpp:531-580` (`ScrambleBytes`) with the same divisor: bytes divisible by the divisor are held and
reversed in runs, then the result is woven front/back. `UnscrambleBytes` at `Packetcontrols.cpp:584-635` is the
same algorithm as `UnscrambleString`.

Implemented in `eostudio-formats/src/edf.rs`: `EdfFile::decode`/`encode`, `decode_file`/`encode_file`,
`scramble_bytes`/`unscramble_bytes`, with `EdfFile { encoding, lines, trailing_newline }`. The round-trip test
`edf::tests::every_edf_round_trips_byte_for_byte` decodes and re-encodes every `data/*.edf` byte-for-byte.

## EHF

### Format

`../eo-verity/client/game/Ctrl_help.cpp:111-174` reads `./help/<name>.ehf` with `TStringList::LoadFromFile` and
looks for the first `<...>` tag on each line:

- `<bold>` — bold text; `<newline>` — blank line; `<title>` — displays the clicked link's text; `<normal noicon>`
  and `<link target>` — ordinary/link lines; a tag argument equal to `noicon` hides the icon
  (`Ctrl_help.cpp:130-165`).
- Tag matching is exact/case-sensitive: the data contains 3 uppercase `<Bold>` lines, which the 0.0.28 client does
  not treat as bold, and 23 misspelt `<normal noicom>` lines (with `noicom`, not `noicon`).
- Lines without a tag are skipped by the client; there is 1 such line in `help/emoticons.ehf`
  (`There are also possibilities to buy an USB numpad to solve this problem.`). Our model keeps it for lossless
  round-trip.
- 31 of 32 files have no trailing CRLF; `help/setup.ehf` is the exception (trailing CRLF yes). All 32 files use
  CRLF, Windows-1252/ASCII text and round-trip byte-for-byte.

Totals over the 32 files: 694 lines; tags: 294 `<newline>`, 216 `normal` (193 `normal noicon` + 23
`normal noicom`), 88 `bold`, 62 `link` (32 `<link index>` — one per file — plus 30 top-level topic links, all in
`index.ehf`), 30 `title`, 3 `Bold`, 1 untagged line. 30 of 32 files have `<title>`; `index.ehf` and `servers.ehf`
do not.

Implemented in `eostudio-formats/src/ehf.rs`: `EhfPage::decode`/`encode`, `decode_file`/`encode_file`, preserving
each line as `{ prefix, tag, text }` (raw tag contents) and `trailing_newline`. The test
`ehf::tests::every_ehf_round_trips_byte_for_byte` passes for all 32 files.

| File | Lines | Tags (tag:count) | Untagged | Trailing CRLF | Sample |
|---|---:|---|---:|---|---|
| `help/FAQ.ehf` | 47 | bold:11, link:1, newline:23, normal:11, title:1 | 0 | no | How do I get rich fast? |
| `help/admins.ehf` | 15 | Bold:3, link:1, newline:7, normal:3, title:1 | 0 | no | Admins, short for Administrator/Moderator are people who supervise game play |
| `help/advice.ehf` | 13 | bold:1, link:1, newline:3, normal:7, title:1 | 0 | no | Keep this rules in mind to keep your account safe: |
| `help/armors.ehf` | 15 | bold:1, link:1, newline:7, normal:5, title:1 | 0 | no | Armor is the name for the clothing you equip to your character. |
| `help/buttons.ehf` | 31 | bold:2, link:1, newline:15, normal:12, title:1 | 0 | no | There are 11 main buttons on your screen, six buttons on the left and five buttons on the … |
| `help/buying.ehf` | 36 | bold:5, link:1, newline:16, normal:13, title:1 | 0 | no | Buying and trading items are essential in game play. |
| `help/chat.ehf` | 33 | bold:4, link:1, newline:16, normal:11, title:1 | 0 | no | There are many ways you can communicate with other online players. Here are a few examples… |
| `help/combat.ehf` | 5 | link:1, newline:2, normal:1, title:1 | 0 | no | The main control to fight something is Ctrl. Walk up to your enemy and press Ctrl while fa… |
| `help/commands.ehf` | 31 | bold:6, link:1, newline:14, normal:9, title:1 | 0 | no | These are various keys you press to perform certain actions in the game. |
| `help/crafting.ehf` | 17 | bold:3, link:1, newline:8, normal:4, title:1 | 0 | no | You can craft special items by going to certain npcs and aquiring items for them. |
| `help/emoticons.ehf` | 31 | bold:2, link:1, newline:10, normal:16, title:1 | 1 | no | Make faces with your character. |
| `help/freeze.ehf` | 13 | bold:2, link:1, newline:6, normal:3, title:1 | 0 | no | Freezing was invented to prevent people from speeding in the game. |
| `help/guild.ehf` | 25 | bold:5, link:1, newline:11, normal:7, title:1 | 0 | no | Guilds are official groups or organizations in the game you can join. |
| `help/hack.ehf` | 13 | bold:2, link:1, newline:6, normal:3, title:1 | 0 | no | EO is secured so there is no reason to worry about someone hacking your account. It is nea… |
| `help/hitpoints.ehf` | 9 | bold:1, link:1, newline:4, normal:2, title:1 | 0 | no | Hitpoints define how much damage your character can take before it dies. The red meter on … |
| `help/index.ehf` | 51 | bold:9, link:31, newline:10, normal:1 | 0 | no | Endless help topics |
| `help/jail.ehf` | 17 | bold:2, link:1, newline:5, normal:8, title:1 | 0 | no | Admins will put you in jail if you cause trouble or break a rule in Endless Online. In jai… |
| `help/keyloggers.ehf` | 23 | bold:2, link:1, newline:11, normal:8, title:1 | 0 | no | Keylogs are not the same as being 'hacked' |
| `help/marriage.ehf` | 24 | bold:4, link:1, newline:11, normal:7, title:1 | 0 | no | You can marry that special someone on the game if you wish. |
| `help/messages.ehf` | 7 | link:1, newline:3, normal:2, title:1 | 0 | no | Leave short messages on the message boards in town and read what others have posted. |
| `help/panels.ehf` | 31 | bold:2, link:1, newline:15, normal:12, title:1 | 0 | no | There are 11 main panels on your screen, size panels on the left and five panels on the ri… |
| `help/paperdoll.ehf` | 17 | bold:1, link:1, newline:7, normal:7, title:1 | 0 | no | The paperdoll is where you equip your characters clothing, armor etc. To access your paper… |
| `help/ranged.ehf` | 11 | bold:1, link:1, newline:5, normal:3, title:1 | 0 | no | Ranged weapons are weapons that can shoot at enemies from afar. |
| `help/reqs.ehf` | 12 | link:1, newline:3, normal:7, title:1 | 0 | no | Make sure you have the following system requirements before installing our Endless Online … |
| `help/scams.ehf` | 37 | bold:6, link:1, newline:17, normal:12, title:1 | 0 | no | Please be wary of different scams and scammers. |
| `help/selling.ehf` | 9 | bold:1, link:1, newline:4, normal:2, title:1 | 0 | no | Sell your items back at the shop you bought it, but you will get less that half of what yo… |
| `help/servers.ehf` | 11 | bold:3, link:1, newline:4, normal:3 | 0 | no | Servers |
| `help/setup.ehf` | 29 | bold:6, link:1, newline:14, normal:7, title:1 | 0 | yes | A useful setup tool is provided with every copy of Endless. You can find it in your start … |
| `help/shortcuts.ehf` | 17 | bold:1, link:1, newline:7, normal:7, title:1 | 0 | no | The paperdoll is where you equip your characters in clothing armor etc. To access your pap… |
| `help/skills.ehf` | 31 | bold:3, link:1, newline:15, normal:11, title:1 | 0 | no | Skills are certain abilties you can learn from skill masters. The third tab on the left is… |
| `help/spells.ehf` | 7 | link:1, newline:3, normal:2, title:1 | 0 | no | Using Spells is quite simple. All you need to do is press the hotkey for the spell you wis… |
| `help/stats.ehf` | 26 | bold:2, link:1, newline:12, normal:10, title:1 | 0 | no | Stats are very important in the game, they help you fight enemies better and help you acqu… |

## setup.ini

`client/config/setup.ini` is **3333 bytes, 119 lines, all ASCII (no non-ASCII bytes), CRLF line endings, with a
final CRLF**. It is Windows-1252/ANSI text with `#` comments, `[SECTION]` headers and `Key=Value` lines. Sections
present: `CONNECTION`, `CONFIGURATION`, `SETTINGS`, `CHAT`, `LANGUAGE`, `CUSTOM`.

The 0.0.28 client's reader (`Configuration.cpp:68-180`) reads the file as raw bytes into a string, splits on
`\n`, removes spaces and CR/LF, uppercases each line (`Configuration.cpp:99-124`), then splits keys at `=` and
compares keys like `HOST`, `PORT`, `FULLSCREEN`, `SKIPINTRO`, etc.; boolean values keep only the letters `O`, `N`,
`F` and are compared to `ON`/`OFF` (`Configuration.cpp:132-180`). We only report it in M0.5; it needs no binary
codec, just text preservation (comments, key order, case and CRLF) if edited in the project.

## EGF

### Reader findings

Implemented in `eostudio-egf` as `inspect(bytes) -> Result<EgfInfo, EgfError>`, a read-only bounds-checked PE
resource walker following `../eo-verity/client/tools/assets/Egf.cpp:1-213` and `Egf.h:28-75`:

- Parses DOS/PE/optional headers, rejects bad signatures, out-of-range offsets, section data past EOF, invalid
  optional magic, resource directory cycles and excessive nesting; every read is checked and errors include the
  byte offset.
- Reads the PE32/PE32+ data directories, maps the resource RVA through the section table, walks the 3-level
  resource directory (`type -> id -> language`), takes the first language per id as `Egf.cpp:169-195` does,
  collects non-`RT_BITMAP` resource types and named bitmap keys, and inspects each RT_BITMAP DIB
  (`BITMAPINFOHEADER` at offset 0: width, height, bit depth, compression, `biClrUsed`/palette size; palette
  entries derive from `biClrUsed` or `1 << bitCount` for <= 8-bit DIBs).
- Every EGF in `client/gfx` parses without error (25 files, **15580 bitmaps** total).

Common PE structure of all 25 0.0.28 EGFs: machine `0x14c` (i386 PE32), 7 sections in every file: `.text` (raw
29696 @ `0x600`), `.data` (raw 9728 @ `0x7a00`), `.tls` (raw 512 @ `0xa000`), `.idata` (raw 1536 @ `0xa200`),
`.edata` (raw 512 @ `0xa800`), `.rsrc` (raw starts at `0xaa00`) and `.reloc` (raw 2048 at a per-file offset); entry
point `0x1000` (non-zero in every file); imports data directory 1 RVA `0xd000` size `0x44c`; exports data
directory 0 RVA `0xe000` size `0x4a`; relocation directory 5 size `0x724`; **no overlay bytes** in any file.
Every file also contains non-bitmap resource **type id 10 (`RT_RCDATA`), 1 item**; there are no named bitmap
entries. All bitmaps have palette size **0 entries / 0 bytes** (all are true-colour 16/24/32 bpp).

| File | Bytes | RT_BITMAP count | ID range | Depth histogram | Compression histogram |
|---|---:|---:|---|---|---|
| `gfx/gfx001.egf` | 9011712 | 47 | 1..=202 (47 ids) | 16bpp×46, 24bpp×1 | BI_RGB(0)×47 |
| `gfx/gfx002.egf` | 6519808 | 70 | 1..=169 (70 ids) | 16bpp×69, 24bpp×1 | BI_RGB(0)×70 |
| `gfx/gfx003.egf` | 3365888 | 726 | 1..=824 (726 ids) | 16bpp×720, 24bpp×5, 32bpp×1 | BI_BITFIELDS(3)×137, BI_RGB(0)×589 |
| `gfx/gfx004.egf` | 6329344 | 539 | 1..=638 (539 ids) | 16bpp×535, 24bpp×4 | BI_BITFIELDS(3)×105, BI_RGB(0)×434 |
| `gfx/gfx005.egf` | 2465792 | 42 | 1..=141 (42 ids) | 16bpp×42 | BI_BITFIELDS(3)×4, BI_RGB(0)×38 |
| `gfx/gfx006.egf` | 11508736 | 1065 | 1..=1164 (1065 ids) | 16bpp×1061, 24bpp×4 | BI_BITFIELDS(3)×82, BI_RGB(0)×983 |
| `gfx/gfx007.egf` | 307712 | 48 | 1..=147 (48 ids) | 16bpp×47, 24bpp×1 | BI_BITFIELDS(3)×13, BI_RGB(0)×35 |
| `gfx/gfx008.egf` | 1006080 | 9 | 1..=108 (9 ids) | 16bpp×9 | BI_RGB(0)×9 |
| `gfx/gfx009.egf` | 2596864 | 801 | 1..=900 (801 ids) | 16bpp×801 | BI_RGB(0)×801 |
| `gfx/gfx010.egf` | 2596864 | 801 | 1..=900 (801 ids) | 16bpp×801 | BI_RGB(0)×801 |
| `gfx/gfx011.egf` | 1713152 | 833 | 1..=2156 (833 ids) | 16bpp×833 | BI_BITFIELDS(3)×404, BI_RGB(0)×429 |
| `gfx/gfx012.egf` | 1713152 | 833 | 1..=2156 (833 ids) | 16bpp×833 | BI_BITFIELDS(3)×404, BI_RGB(0)×429 |
| `gfx/gfx013.egf` | 5977088 | 1101 | 1..=2572 (1101 ids) | 16bpp×1101 | BI_BITFIELDS(3)×1099, BI_RGB(0)×2 |
| `gfx/gfx014.egf` | 6099456 | 1123 | 1..=2622 (1123 ids) | 16bpp×1121, 24bpp×2 | BI_BITFIELDS(3)×1102, BI_RGB(0)×21 |
| `gfx/gfx015.egf` | 432640 | 151 | 1..=593 (151 ids) | 16bpp×148, 32bpp×3 | BI_RGB(0)×151 |
| `gfx/gfx016.egf` | 432640 | 151 | 1..=593 (151 ids) | 16bpp×148, 32bpp×3 | BI_RGB(0)×151 |
| `gfx/gfx017.egf` | 14903296 | 1285 | 1..=7417 (1285 ids) | 16bpp×1285 | BI_BITFIELDS(3)×1205, BI_RGB(0)×80 |
| `gfx/gfx018.egf` | 14903296 | 1285 | 1..=7417 (1285 ids) | 16bpp×1285 | BI_BITFIELDS(3)×1205, BI_RGB(0)×80 |
| `gfx/gfx019.egf` | 958464 | 246 | 1..=1066 (246 ids) | 16bpp×246 | BI_BITFIELDS(3)×210, BI_RGB(0)×36 |
| `gfx/gfx020.egf` | 976384 | 252 | 1..=1066 (252 ids) | 16bpp×252 | BI_BITFIELDS(3)×216, BI_RGB(0)×36 |
| `gfx/gfx021.egf` | 25147904 | 3081 | 1..=6918 (3081 ids) | 16bpp×3045, 24bpp×36 | BI_BITFIELDS(3)×3026, BI_RGB(0)×55 |
| `gfx/gfx022.egf` | 1697280 | 70 | 1..=169 (70 ids) | 16bpp×70 | BI_RGB(0)×70 |
| `gfx/gfx023.egf` | 3191296 | 947 | 1..=1048 (947 ids) | 16bpp×936, 24bpp×11 | BI_BITFIELDS(3)×1, BI_RGB(0)×946 |
| `gfx/gfx024.egf` | 5924864 | 59 | 1..=201 (59 ids) | 16bpp×59 | BI_RGB(0)×59 |
| `gfx/gfx025.egf` | 171520 | 15 | 1..=114 (15 ids) | 16bpp×14, 24bpp×1 | BI_RGB(0)×15 |

## 0.3.29K graphics

The 0.3.29K `GfxVault::OpenLibrary` loads each `gfx\gfxNNN.egf` directly with
`LoadLibraryExA(path.c_str(), 0, 35)` (`client/game-0.3.29k/Gfxvault.cpp:40-63`); its file name comes from
`MainForm->files->GetGfxPath(file_number)` (`Gfxvault.cpp:65-71`). There is no content decryption or
de-obfuscation step in `GfxVault` or in `GfxController`: `Gfxprotection.cpp` only obtains the path by decoding the
obfuscated string `".!G!G.e"` in `DecodePath` (`Gfxprotection.cpp:670-699`) and then uses the loaded module as a
resource library. By contrast the 0.0.28 client's `Gfxprotection.cpp` calls `LoadLibraryA` on the path produced
by `StringContainer::GetGfxPath` (`client/game/Gfxprotection.cpp:340,347`; `Stringunit.cpp:124-135`), which is also
just a scrambled file-name string (`Stringunit.cpp:124-135`), not an encrypted file. Thus, from the 0.3.29K
loader/vault code, the graphics format is still a PE resource DLL loaded as a resource image, differing in the
loader flags (`35` vs plain `LoadLibraryA`) and path-name obfuscation, not in EGF payload protection or
encryption; the 0.3.29K EGF files themselves are not in the 0.0.28 test archive, so this conclusion is based on
the loader code and the 0.0.28 EGF structure above.

## Audio

| Folder | Files | Extensions | Detected formats |
|---|---:|---|---|
| `sfx/` | 153 | `.wav` (153) | WAV RIFF/WAVE (153); `sfxNNN`, `guiNNN`, `harNNN` categories (81 + 36 + 36) |
| `mfx/` | 46 | `.mid` (45), `.txt` (1) | MIDI `MThd` (45), text (`mfx/readme.txt`) |
| `jbox/` | 20 | `.mid` (20) | MIDI `MThd` (18), RIFF `RMID` (2: `jbox016.mid`, `jbox017.mid`) |

These are passthrough audio assets (`DESIGN.md §4.1`); no codec is implemented in M0.5. The 153 WAVs are sampled
as RIFF/WAVE and the MIDI files start with `MThd`; `jbox016.mid` and `jbox017.mid` are RIFF-wrapped `RMID` files
despite their `.mid` extension.

Other client files not covered by a table: `Esrc.exe`, `Start.url`, `Website.url`, `econfig.exe`, `eirc.exe`,
`endless.exe`, `maps/00001.emf` (a client-side map) and `screen/readme.txt` (8 files; plus 4 client pubs, 12 EDF,
32 EHF, 25 EGF, 1 setup.ini, 153+46+20 audio = 301 total).

## Implications for M1/M2

Concrete recommendations for the next milestones:

1. **Use eolib directly and byte-exactly for:** `Ecf`, `Enf`, all five server-side pubs (`DropFile`, `InnFile`,
   `SkillMasterFile`, `ShopFile`, `TalkFile`), and 275/282 numeric `Emf` maps. All of these round-trip from the
   unmodified eolib types on the 0.0.28 test data. Still validate `Enf` `boss`/`child` values are 0/1 before
   re-encoding because eolib's `bool:short` would collapse other values, and preserve the original server's
   `hp < 1 -> 1` in-memory clamp separately from the stored byte.
2. **Write our own EIF reader/writer (or a raw-record wrapper around eolib's `EifRecord`):** eolib drops the
   unnamed `weapon_target_area` char (`protocol.xml:141-142`) and always writes 0; 287/491 server items (280/484
   client items) store 100 there, so eolib cannot satisfy D10 byte identity. The wrapper must store that byte per
   record. Also model the 0.0.28 STR-requirement quirk explicitly: the original reads the 2-byte field one byte
   early (`Itemvalues.cpp:98`; EOSERV_IMPORT §4.2), so the project must either record raw EIF bytes or a
   `str_requirement_effective` compatibility view while exporting the exact raw layout; eolib's correctly aligned
   `str_requirement` must not hide the 0.0.28 server/client semantics.
3. **Write our own ESF reader/writer (or a wrapper with extra bytes):** preserve the unnamed `esf_constant` char
   (0 on 21/32 spells, 1 on 11; eolib hardcodes 1 per `protocol.xml:272-273`) and preserve `skill_range_area`
   (`protocol.xml:281-282`) as a raw byte for future files. The rest of the `EsfRecord` layout and names agree
   with `Skillvalues.cpp:79-94`.
4. **Wrap or extend `Emf` for the map name field:** eolib's `Map` type matches the map body (including all 130
   signs) and is safe for 275 maps, but its decode/encode normalises bytes after the 24-byte name's `0xFF`
   terminator to `0xFF` padding, breaking 7 maps (`00018`, `00031`, `00032`, `00035`, `00036`, `00044`,
   `00045`). Store the raw 24-byte name field (or make our own `Emf` wrapper) to satisfy D10. Keep the non-numeric
   map variants as passthrough until M7 (DESIGN.md §12).
5. **Part handling and checksums:** the test data has only `001` parts, but M1 import/export must handle 900-record
   item/npc/spell parts and 250-record class parts (EOSERV_IMPORT §4.2 lines 345-355), carry each header's `rid`
   checksum unchanged, and preserve an `eof` record if encountered (not present in this dump). Do not assume the
   server and client pubs are identical: `dat001.eif` and `dtn001.enf` differ between the two test folders in
   `rid`, record count and record content.
6. **Fallback for unhandled server files:** `quests/*.txt` (including the unusual `.txt2` file) belongs to the
   planned own error-tolerant quest parser (DESIGN D4/D13); `pub/dbb001.ebf` and `pub/dvf001.evf` remain
   passthrough files (DESIGN §4.1). Do not use eolib for these.
7. **EDF and EHF are solved as byte-exact codecs:** use the `eostudio-formats::edf` model with explicit
   `EdfEncoding` (`Plain`, `LineScramble(7)`, `WholeFileScramble(26)`) and `trailing_newline`, because dat003 is
   a whole-file colon-separated word filter while dat004–dat012 are per-line scrambled, and dat001/dat002 plain.
   Preserve Windows-1252 and CRLF/trailing-CRLF exactly; dat013/captcha is absent from the test data. For EHF
   keep raw tag contents (including the 3 `<Bold>` lines and 23 `normal noicom` lines) and the one untagged line
   so an edit/export remains deterministic and the client's exact tag matching is not silently changed.
8. **setup.ini:** treat as raw text/INI (ASCII/CP1252, CRLF, `#` comments, section/key order) in the project's
   `client/config/` tree; if a structured editor is added later, keep unknown keys/comments byte-identically.
9. **EGF for M2:** the read-only hardened walker is in place, but M2 still needs the writer (minimal PE), full
   hardening/fuzzing and size caps per DESIGN §4.7. The 0.0.28 files all carry code/data/TLS/imports/exports/reloc
   sections, an entry point of `0x1000`, a non-bitmap `RT_RCDATA` (type 10) resource, and no overlay; those must
   be dropped from clean output, leaving only RT_BITMAP resources. All bitmaps are 16/24/32-bit true-colour with
   BI_RGB or BI_BITFIELDS (the latter needs the 12-byte masks after the 40-byte `BITMAPINFOHEADER` in the bitmap
   decoder), and no palette is needed for the 0.0.28 set. The 0.3.29K loader code shows no EGF content
   encryption, only a different path-name loader flag, so the same PE-resource model applies; verify the minimal
   PE fields against the client in M2 as planned.
