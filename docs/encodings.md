# Endless Online encodings

This is the M4.9 task I survey of every encoding used by the files EO Studio
reads or writes. It is the input for M5's schema editor and M7's map schema
(M4.9.md:83-84). It describes the 2013-era Endless Online data files as they
are actually stored, records what today's layout language in
`crates/eostudio-core/src/schema/model.rs` can express, and sketches the
schema additions needed for the rest.

Citations are `path:line` relative to this repository or to the read-only
reference trees `../eo-verity`, `../etheos`, `../reoserv` and
`../eolib-rs`; eolib 3.4.0 is cited as `eolib 3.4.0 ...`. The preset schemas
in `crates/eostudio-core/presets/0.3.x/` and `.../0.0.28/` describe the
current 0.3.x and 0.0.28 binary layouts; their comments cite the reference
code. Both presets use the same binary layouts for these tables; the only
difference in the surveyed records is the `Discover` spell-type value in the
0.3.x preset (`crates/eostudio-core/presets/0.3.x/spells.toml:21-31` versus
`crates/eostudio-core/presets/0.0.28/spells.toml:21-30`).

## 1. Primitive encodings

### 1.1 EO numbers: `char`, `short`, `three`, `int`

EO numbers are base-253 little-endian-ish digit strings with a base-253
capacity: a `char` is one byte, `short` two, `three` three and `int` four.
Each digit is stored as `digit + 1` (1..=253); `0xFE` (254) is padding that
terminates decoding, and a stored zero byte decodes as -1 in the client's
routine. The largest valid value of a field of `n` bytes is
`253^n - 1`:

| Encoding | Bytes | Capacity (`0..=`) | Equation | Source |
|---|---:|---:|---|---|
| `char` | 1 | 252 | 253 − 1 | `eolib 3.4.0 src/data/mod.rs:1-11`; `../eolib-rs/eo-protocol/docs/encoding.md:4-13`; `crates/eostudio-core/src/schema/model.rs:10-24` |
| `short` | 2 | 64,008 | 253² − 1 | same |
| `three` | 3 | 16,194,276 | 253³ − 1 | same |
| `int` | 4 | 4,097,152,080 | 253⁴ − 1 | same |

The encode and decode routines are in `eolib 3.4.0 src/data/mod.rs:120-154`
and `:199-211`; the pseudo-code, including the `0xFE` stop rule, is
`../eolib-rs/eo-protocol/docs/encoding.md:17-90`. `EoReader::get_char` /
`get_short` / `get_three` / `get_int` read 1/2/3/4 bytes and call that
decoder (`eolib 3.4.0 src/data/eo_reader.rs:179-214`); the writer rejects
values over the capacity (`eolib 3.4.0 src/data/eo_writer.rs:78-114`). EO
numbers are **not** IEEE/endian machine integers: a stored byte is incremented
by one and the upper bytes are `0xFE` padded (`encoding.md:17-47`). Every
numeric field, length, count and version in the pub files, server pubs, EMF
maps and Deep files uses EO numbers except where noted below (EGF).

Today the schema layout language has `char`, `short`, `three`, `int` as both
header-item and record-item encodings (`crates/eostudio-core/src/schema/model.rs:625-671`,
`724-731`; `docs/schema.md:245-248`, `272-276`). The codec reads them through
`EoReader` and writes them through `EoWriter` (`crates/eostudio-formats/src/codec.rs:186-228`,
`257-303`). EMF's own reader uses the same primitives (`crates/eostudio-formats/src/emf.rs:918-989`).

### 1.2 Raw byte

A raw `byte` is one unencoded byte, `0..=255`, and is supported as
`encoding = "byte"` (`crates/eostudio-core/src/schema/model.rs:23-24`, `625-671`;
`crates/eostudio-formats/src/codec.rs:211`, `286-289`; `docs/schema.md:249`).
No surveyed 2013 pub, server pub, map, EDF or EHF field is a raw byte: their
numbers are all EO numbers and their strings are byte strings. Raw bytes
occur in the EGF PE/DIB format (`crates/eostudio-egf/src/pe.rs:76-94`;
`crates/eostudio-egf/src/bitmap.rs:423-505`) and are useful for arbitrary
reserved fields or future formats.

### 1.3 Text encoding: Windows-1252 and line endings

All text in the 2013 data files is Windows-1252 (CP1252): eolib decodes
length-prefixed and fixed strings with `WINDOWS_1252`
(`eolib 3.4.0 src/data/eo_reader.rs:226-263`), the original client reads EDF
and EHF through Borland's ANSI `TStringList`
(`../eo-verity/client/game/Ctrl_credits.cpp:59-110`,
`../eo-verity/client/game-0.3.29k/Ctrl_help.cpp:112-120`), and EO Studio maps
all 256 bytes losslessly, including the five undefined CP1252 bytes
(`crates/eostudio-core/src/text.rs:1-60`). Encoding a character outside
CP1252 is an error with the byte offset (`crates/eostudio-core/src/text.rs:45-60`;
`crates/eostudio-formats/src/codec.rs:1239-1261`). EDF and EHF use CRLF line
endings and preserve whether the file ends with CRLF; lone CR or LF is
rejected (`crates/eostudio-core/src/text.rs:62-107`; `crates/eostudio-formats/src/edf.rs:50-106`;
`crates/eostudio-formats/src/ehf.rs:84-105`).

### 1.4 Strings: four distinct shapes

1. **Length-prefixed bytes** — a length prefix (EO `char` or `short`) followed
   by that many CP1252 bytes, with no terminator or padding. Used by pub
   record names (`../eolib-rs/eo-protocol/xml/pub/protocol.xml:86-87`, `180-181`,
   `215-216`, `262-265`), inn questions/answers (`protocol.xml:28-31`), talk
   messages (`protocol.xml:196-197`), and Deep names/messages
   (`../reoserv/src/utils/load_shop_file.rs:109-110`,
   `load_inn_file.rs:122-123`, `load_talk_file.rs:86-92`). Supported by
   `string` with `prefix = "char" | "short"` or a named `length` item
   (`crates/eostudio-core/src/schema/model.rs:749-751`, `765-772`;
   `crates/eostudio-formats/src/codec.rs:592-648`, `1382-1431`;
   `docs/schema.md:251`, `264-270`). The prefix is written immediately before
   the bytes by the codec when `prefix` is used (`codec.rs:1413-1430`).
2. **Fixed-width padded bytes** — a fixed number of bytes, padded with a
   given byte value; decoding strips trailing pad bytes (`codec.rs:649-681`,
   `1432-1468`). Supported by `fixed_string` (`length` required, `pad`
   optional, default 0; `model.rs:752-755`; `docs/schema.md:252`). The only
   such field in the surveyed binary formats is the 24-byte EMF map name, but
   that field is also obfuscated, so it needs the encoded-string variant below
   (`../eolib-rs/eo-protocol/xml/map/protocol.xml:166`).
3. **EMF encoded strings** — map name and sign text are Windows-1252 bytes
   transformed by the client's `DeobfuscateString`: reverse the buffer and
   mirror bytes 34..=125 by position and parity (`../eo-verity/client/game-0.3.29k/Packetcontrols.cpp:638-691`;
   `../eo-verity/client/game/Packetcontrols.cpp:647-692`; eolib
   `eolib 3.4.0 src/data/mod.rs:228-270`; local implementation
   `crates/eostudio-formats/src/emf.rs:1088-1127`). The map name is a fixed
   24-byte field padded with `0xFF` and cut at the first `0xFF`
   (`map/protocol.xml:166`; `emf.rs:22-25`, `251-254`, `426-443`, `1091-1095`;
   `../eo-verity/client/game-0.3.29k/Mapprotection.cpp:161-182`;
   `../eo-verity/client/adapt/MapName.h:1-15`). Sign text is a length-prefixed
   encoded string whose stored `short` length is one more than the text bytes
   (`map/protocol.xml:109-115`; `emf.rs:365-389`, `523-551`); the trailing
   `title_length` `char` is appended after the encoded bytes, and the 0.3.29K
   client deobfuscates the bytes plus that trailing byte together, taking the
   first decoded byte as the title length (`Mapprotection.cpp:435-450`;
   `../eo-verity/client/game-0.3.29k/Sys_mouse.cpp:3255-3273`). Not supported
   by today's layout language (see §4).
4. **Break-separated strings (0xFF)** — the EO protocol/chunked-reading format
   splits data fields on raw `0xFF` "break" bytes; eolib's reader has a
   chunked mode that finds the next `0xFF` (`eolib 3.4.0 src/data/eo_reader.rs:112-154`;
   `../eolib-rs/eo-protocol/docs/chunks.md:9-45`, `56-68`;
   `../eolib-rs/eo-protocol/docs/elements.md:169-175`). The server uses these
   breaks when it builds client packets from data files, e.g. inn questions
   (`../eo-verity/server/src/game/Innvalues.cpp:142-154`), skill-master open
   data (`../eo-verity/server/src/game/Learnvalues.cpp:155-185`), shop open
   data (`../eo-verity/server/src/game/Shopvalues.cpp:268-311`), and NPC
   talk/attack packets (`../eo-verity/server/src/game/Npccontrol.cpp:349-354`).
   **No surveyed data file format uses 0xFF as a string separator.** EMF uses
   0xFF as a padding/terminator byte (`emf.rs:909-915`, `1091-1095`), which is
   a different rule. Break-separated strings are therefore not a data-file
   encoding requirement for the record schema, but are noted here because
   they are the one EO string encoding not present in the files.

### 1.5 File-level and text-format encodings (not record-body encodings)

- **EO pub header** — 3 raw ASCII magic bytes, two EO `short` checksum/rid
  values, an EO `short` record count, an EO `char` version, then records
  (`../eo-verity/server/src/game/Itemvalues.cpp:66-79`,
  `../eolib-rs/eo-protocol/xml/pub/protocol.xml:146-153`, `204-211`,
  `227-234`, `301-308`). The checksum is CRC32 of the bytes from offset 7
  onward split into two numbers (`../reoserv/src/utils/load_item_file.rs:89-103`;
  `load_npc_file.rs:70-83`; `load_spell_file.rs:83-97`;
  `load_class_file.rs:57-71`) and is carried through by EO Studio rather than
  recomputed (`crates/eostudio-formats/src/codec.rs:960-1008`;
  `crates/eostudio-formats/src/vanilla.rs:157-176`).
- **Deep pub header** — the same 3-byte magic followed by two skipped EO
  `short`s, an EO `short` record count and an EO `char` version
  (`../reoserv/src/utils/load_shop_file.rs:88-102`,
  `load_skill_master_file.rs:82-96`, `load_drop_file.rs:64-78`,
  `load_inn_file.rs:101-115`, `load_talk_file.rs:62-76`). The checksums are
  carried in the project, the count is recomputed and the version is written
  (`codec.rs:960-1008`).
- **EDF text transform** — `EdfEncoding::Plain` (dat001/002),
  `LineScramble(7)` (dat004..dat012) and `WholeFileScramble(26)` (dat003)
  (`crates/eostudio-formats/src/edf.rs:30-39`, `108-127`;
  `../eo-verity/client/game/Datafile.h:4-19`). The scramble holds runs of
  bytes divisible by the divisor, reverses each run, then weaves the result
  front/back; unscramble is its inverse (`../eo-verity/client/game-0.3.29k/Packetcontrols.cpp:526-635`;
  `../eo-verity/client/game/Stringunit.cpp:226-280`; `edf.rs:140-210`).
  The word-filter file (dat003) is unscrambled as a whole with divisor 26 and
  split on `:` (`../eo-verity/client/game-0.3.29k/Packetcontrols.cpp:52-79`;
  `../eo-verity/client/game/Packetcontrols.cpp:47-79`), while dialog/UI/song
  text files are unscrambled per line with divisor 7
  (`../eo-verity/client/game-0.3.29k/Stringunit.cpp:44-120`);
  dat001/dat002 are plain text (`Ctrl_credits.cpp:59-110`).
- **EHF tagged lines** — Windows-1252 CRLF lines, each optionally carrying one
  `<tag>` between `<` and `>`; known tags are `title`, `bold`, `newline`,
  `normal`/`normal noicon`, `link target`/`link target noicon`, and unknown
  tags/lines are tolerated and preserved (`crates/eostudio-formats/src/ehf.rs:1-29`,
  `84-105`, `116-144`; `../eo-verity/client/game-0.3.29k/Ctrl_help.cpp:110-172`).
- **EGF PE/DIB** — native little-endian Windows PE structures, no EO numbers.
  Described only as far as a schema could model them in §3.5.

## 2. Record formats

All record bodies below are in file order; EO encodings are abbreviated `C`
= `char`, `S` = `short`, `T` = `three`, `I` = `int`, `B` = raw byte.
Strings are CP1252. Counts and lengths are EO numbers unless stated. Lists
with a count are read before their data (length-prefixed array), and fixed
arrays are written with their fixed width. Fields marked *reserved* are
preserved but hidden.

### 2.1 EIF — items (`pub/datNNN.eif`)

- Header: `EIF` (3 raw bytes), `rid[0]` S, `rid[1]` S, total item count S,
  version C (`../eo-verity/server/src/game/Itemvalues.cpp:65-79`;
  `../eolib-rs/eo-protocol/xml/pub/protocol.xml:146-153`;
  `crates/eostudio-core/presets/0.3.x/items.toml:758-779`).
- Split parts: files `dat001.eif`, `dat002.eif`, ...; the first part's header
  carries the total count, each part holds up to 900 records, and loading
  continues until the total is reached (`Itemvalues.cpp:44-114`;
  `crates/eostudio-formats/src/vanilla.rs:211-219`). A trailing `name == "eof"`
  record is an export artifact dropped on import and kept as manifest
  metadata if present (`../etheos/src/eodata.cpp:121-124`;
  `../reoserv/src/utils/load_item_file.rs:82-85`; `vanilla.rs:324-340`,
  `424-437`).
- Record body, in order (`protocol.xml:84-144`; server reader
  `Itemvalues.cpp:82-103`; client reader
  `../eo-verity/client/game-0.3.29k/Itemvalues.cpp:128-205`; preset layout
  `items.toml:781-948`):
  `name_length` C; `name` string[name_length]; `graphic_id` S; `type` C;
  `subtype` C; `special` C; `hp` S; `tp` S; `min_damage` S; `max_damage` S;
  `accuracy` S; `evade` S; `armor` S; `return_damage` C; `str` C; `intl` C;
  `wis` C; `agi` C; `con` C; `cha` C; `light_resistance` C;
  `dark_resistance` C; `earth_resistance` C; `air_resistance` C;
  `water_resistance` C; `fire_resistance` C; `spec1` T; `spec2` C; `spec3`
  C; `level_requirement` S; `class_requirement` S; `str_requirement` S;
  `int_requirement` S; `wis_requirement` S; `agi_requirement` S;
  `con_requirement` S; `cha_requirement` S; `element` C; `element_damage` C;
  `weight` C; `reserved_weapon_target_area` C (the unnamed byte in
  `protocol.xml:141-142`; server reads it at offset 57,
  `Itemvalues.cpp:103`, and client at `Itemvalues.cpp:165`); `size` C.
- Narrower ranges: `type` is an enum 0..29 (`ItemType`,
  `protocol.xml:13-52`), `subtype` 0..4 (`ItemSubtype`, `:54-61`), `special`
  0..5 (`ItemSpecial`, `:63-70`), `element` 0..6 (`Element`, `:3-10`),
  `size` 0..7 (`ItemSize`, `:72-82`). The two-byte fields hold 0..64008 and
  char fields 0..252 (`docs/schema.md:272-276`); the preset sets those exact
  storage bounds and uses enum validation for the enums (`items.toml:123-160`,
  `563-690`, `692-757`). `level_requirement` is a short in the file but the
  effective level cap is `min(formulas.toml max_level, 64008)`
  (`docs/schema.md:278-287`). The 0.0.28 STR requirement quirk reads the
  aligned 0.3.x layout one byte early; EO Studio stores the aligned field
  (`items.toml:610-625`).
- Also note: `reserved_weapon_target_area` is not always 0 (280 items store
  100 in the client pub; M0 survey `docs/milestones/M0-survey.md:146,366-368`),
  so it must remain a reserved field, not be hardcoded.

### 2.2 ENF — NPCs (`pub/dtnNNN.enf`)

- Header: `ENF`, `rid[0]` S, `rid[1]` S, total NPC count S, version C
  (`../eo-verity/server/src/game/Npcvalues.cpp:66-78`;
  `../eolib-rs/eo-protocol/xml/pub/protocol.xml:204-211`;
  `crates/eostudio-core/presets/0.3.x/npcs.toml:381-402`).
- Split parts: `dtn001.enf`, ... up to 900 records per part, first header
  holds the total (`Npcvalues.cpp:44-103`; `vanilla.rs:211-219`), with the
  same trailing `eof` rule (`../etheos/src/eodata.cpp:219-222`;
  `../reoserv/src/utils/load_npc_file.rs:82-85`; `vanilla.rs:324-340`).
- Record body (`protocol.xml:178-211`; `Npcvalues.cpp:81-95`; client
  `../eo-verity/client/game-0.3.29k/Npcvalues.cpp:149-190`; preset
  `npcs.toml:404-491`): `name_length` C; `name` string[name_length];
  `graphic_id` S; `race` C; `boss` S; `child` S; `type` S; `behavior_id` S;
  `hp` T; `tp` S; `min_damage` S; `max_damage` S; `accuracy` S; `evade` S;
  `armor` S; `return_damage` C; `element` S; `element_damage` S;
  `element_weakness` S; `element_weakness_damage` S; `level` C;
  `experience` T.
- Narrower ranges/encoding quirks: `type` is `NpcType` 0..15 (`protocol.xml:155-176`);
  `element` and `element_weakness` are `Element` 0..6 (`:3-10`). `boss` and
  `child` are declared `bool:short` in eolib (`protocol.xml:184-185`) but the
  original stores arbitrary `short` values and treats non-zero as true
  (`Npcvalues.cpp:299-300`; M0 survey `M0-survey.md:363-365`); the preset keeps
  them as `int` 0..64008 with checkbox/choice editor hints rather than losing
  other values (`npcs.toml:97-124`). `hp` and `experience` are `three`
  (0..16194276); other numeric bounds are capacity bounds.

### 2.3 ESF — spells/skills (`pub/dslNNN.esf`)

This is the spell pub, not the shop `dts001.esf` (which has magic `ESF` too).

- Header: `ESF`, `rid[0]` S, `rid[1]` S, total skill count S, version C
  (`../eo-verity/server/src/game/Skillvalues.cpp:59-73`;
  `../eolib-rs/eo-protocol/xml/pub/protocol.xml:301-308`;
  `crates/eostudio-core/presets/0.3.x/spells.toml:460-481`).
- Split parts: `dsl001.esf`, ... up to 900 records, first header holds total
  (`Skillvalues.cpp:37-105`; `vanilla.rs:211-219`), trailing `eof` rule
  (`../etheos/src/eodata.cpp:322-325`;
  `../reoserv/src/utils/load_spell_file.rs:76-79`; `vanilla.rs:324-340`).
- Record body (`protocol.xml:260-299`; server `Skillvalues.cpp:76-94`;
  client `../eo-verity/client/game-0.3.29k/Skillvalues.cpp:142-194`; preset
  `spells.toml:483-619`): `name_length` C; `chant_length` C;
  `name` string[name_length]; `chant` string[chant_length]; `icon_id` S;
  `graphic_id` S; `tp_cost` S; `sp_cost` S; `cast_time` C; `nature` C;
  `reserved_esf_constant` C; `type` T; `element` C; `element_power` S;
  `target_restrict` C; `target_type` C; `target_time` C;
  `reserved_skill_range_area` C; `max_skill_level` S; `min_damage` S;
  `max_damage` S; `accuracy` S; `evade` S; `armor` S; `return_damage` C;
  `hp_heal` S; `tp_heal` S; `sp_heal` C; `str` S; `intl` S; `wis` S;
  `agi` S; `con` S; `cha` S.
- Narrower ranges/quirk: `nature` is 0..1 (`SkillNature`), `type` is 0..3
  (`SkillType`, underlying `three` in `protocol.xml:241-245`; 0.3.x adds
  `Discover = 3`, `spells.toml:25-31`), `element` 0..6, `target_restrict`
  0..2, `target_type` 0..3 (`protocol.xml:236-258`). `type` is encoded as
  `three` although only values 0..3 occur (`spells.toml:529-531`).
  `reserved_esf_constant` is declared as constant `1` in eolib but 21 spells
  store 0 (M0 survey `M0-survey.md:147,373-375`), so it is a reserved `char`
  field (`spells.toml:162-172`, `525-527`). `reserved_skill_range_area` is
  the unnamed zero byte in `protocol.xml:281-282` (`spells.toml:248-258`,
  `553-555`).

### 2.4 ECF — classes (`pub/datNNN.ecf`)

- Header: `ECF`, `rid[0]` S, `rid[1]` S, total class count S, version C
  (`../eo-verity/server/src/game/Classvalues.cpp:58-71`;
  `../eolib-rs/eo-protocol/xml/pub/protocol.xml:227-234`;
  `crates/eostudio-core/presets/0.3.x/classes.toml:129-150`).
- Split parts: `dat001.ecf`, ... up to 250 records per part (`Classvalues.cpp:36-91`;
  `vanilla.rs:211-219`), trailing `eof` rule (`../etheos/src/eodata.cpp:403-406`;
  `../reoserv/src/utils/load_class_file.rs:50-53`; `vanilla.rs:324-340`).
- Record body (`protocol.xml:213-225`; `Classvalues.cpp:73-83`;
  `../eo-verity/client/game-0.3.29k/Classvalues.cpp:140-168`; preset
  `classes.toml:152-191`): `name_length` C; `name` string[name_length];
  `parent_type` C; `stat_group` C; `str` S; `intl` S; `wis` S; `agi` S;
  `con` S; `cha` S.
- Narrower ranges: `parent_type` references another class and is 0..252
  (`classes.toml:24-36`); `stat_group` is a char but only 0..3 selects a
  combat stat group (other values add flat stats only; `classes.toml:38-49`).

### 2.5 Vanilla server pubs

These five files have no checksum/count/version header; their magic alone is
checked and records run to end of file (`Shopvalues.cpp:47-78`,
`Learnvalues.cpp:46-72`, `Npcvalues.cpp:133-147`, `181-196`,
`Innvalues.cpp:45-77`). The codec's no-`record_count` mode reads records until
EOF and rejects a layout that consumes no bytes (`codec.rs:392-419`).

#### 2.5.1 Shops — `pub/dts001.esf`

- Header: `ESF` only (`../eo-verity/server/src/game/Shopvalues.cpp:47-49`;
  `../eolib-rs/eo-protocol/xml/pub/server/protocol.xml:188-192`;
  `crates/eostudio-core/presets/0.3.x/shops.toml:119-120`).
- Record body (`protocol.xml:168-186`; `Shopvalues.cpp:52-76`; preset
  `shops.toml:122-176`): `behavior_id` S; `name_length` C;
  `name` string[name_length]; `min_level` C; `max_level` C;
  `class_requirement` C; `trades_count` S; `crafts_count` C;
  `trades[trades_count]` repeated `{ item_id S, buy_price T, sell_price T,
  max_amount C }`; `crafts[crafts_count]` repeated `{ item_id S,
  ingredients[4] repeated { item_id S, amount C } }`.
- Notes: fixed four-ingredient array is `array count = 4`
  (`shops.toml:172-175`; `protocol.xml:162-166`). `class_requirement` is a
  reference to classes and `item_id`/`min_level`/`max_level` are semantically
  constrained by other records (preset fields `shops.toml:42-118`). Ids are
  behavior ids shared with NPC type Shop (`protocol.xml:170-171`). The server
  reader's loop condition is `data.Length() > 9` (`Shopvalues.cpp:78`),
  whereas the codec reads until EOF.

#### 2.5.2 Skill masters — `pub/dsm001.emf`

- Header: `EMF` only (`../eo-verity/server/src/game/Learnvalues.cpp:46-48`;
  `../eolib-rs/eo-protocol/xml/pub/server/protocol.xml:134-138`;
  `crates/eostudio-core/presets/0.3.x/skill_masters.toml:103-104`). Note the
  same `EMF` magic as map files; the table is identified by filename
  `dsm001.emf` (`vanilla.rs:115-116`, `221-229`).
- Record body (`protocol.xml:114-132`; `Learnvalues.cpp:51-70`; preset
  `skill_masters.toml:106-153`): `behavior_id` S; `name_length` C;
  `name` string[name_length]; `min_level` C; `max_level` C;
  `class_requirement` C; `skills_count` S; `skills[skills_count]` repeated
  `{ skill_id S, level_requirement C, class_requirement C, price I,
  skill_requirements[4] S, str_requirement S, wis_requirement S,
  int_requirement S, agi_requirement S, con_requirement S,
  cha_requirement S }`.
- INT/WIS wire naming: the canonical fields are `int_requirement` (INT) and
  `wis_requirement` (WIS), but the original server/client wire order puts the
  WIS check at offset +18 and the INT check at +20
  (`../eo-verity/server/src/game/Learnvalues.cpp:66-68`,
  `../eo-verity/server/src/game/Packets.cpp:5570-5572`,
  `../eo-verity/client/game-0.3.29k/Packetproces.cpp:4368-4376`). The vanilla
  preset deliberately binds `wis_requirement` before `int_requirement`
  (`skill_masters.toml:147-149`); Deep/reoserv binds `int_requirement` first
  (`skill_masters.toml:220-222`; `docs/schema.md:688-700`). This is a field
  *semantic* order distinct from the `protocol.xml:94-102` naming
  (`str_requirement`, `int_requirement`, `wis_requirement`); the schema
  layout order is what determines bytes. `skill_requirements` is a fixed
  four-short array (`protocol.xml:91-93`).

#### 2.5.3 Drops — `pub/dtd001.edf`

- Header: `EDF` only (`../eo-verity/server/src/game/Npcvalues.cpp:133-135`;
  `../eolib-rs/eo-protocol/xml/pub/server/protocol.xml:20-24`; preset
  `crates/eostudio-core/presets/0.3.x/drops.toml:49-50`). Records continue
  until end of file (`Npcvalues.cpp:136-147`).
- Record body (`protocol.xml:3-18`; `Npcvalues.cpp:138-145`; preset
  `drops.toml:52-69`): `npc_id` S; `drops_count` S;
  `drops[drops_count]` repeated `{ item_id S, min_amount T, max_amount T,
  rate S }`.
- Narrower range: `rate` is a chance in 1/64000 units (roll is
  `random(64000)`, `Npcvalues.cpp:256-286`); the stored `short` can hold
  64,008, and the preset declares the capacity bound with the `drop_rate`
  role (`drops.toml:32-47`; `docs/schema.md:317-318`). `max_amount` should be
  at least `min_amount` for the server's roll (`Npcvalues.cpp:275-280`).

#### 2.5.4 Inns — `pub/din001.eid`

- Header: `EID` only (`../eo-verity/server/src/game/Innvalues.cpp:45-47`;
  `../eolib-rs/eo-protocol/xml/pub/server/protocol.xml:75-79`; preset
  `crates/eostudio-core/presets/0.3.x/inns.toml:200-201`).
- Record body (`protocol.xml:26-73`; `Innvalues.cpp:50-75`; preset
  `inns.toml:203-264`): `behavior_id` S; `name_length` C;
  `name` string[name_length]; `spawn_map` S; `spawn_x` C; `spawn_y` C;
  `sleep_map` S; `sleep_x` C; `sleep_y` C; `alternate_spawn_level` C;
  `alternate_spawn_map` S; `alternate_spawn_x` C; `alternate_spawn_y` C;
  `questions` fixed three pairs, each `{ question_length C;
  question string[question_length]; answer_length C;
  answer string[answer_length] }`.
- Fixed array/`pad_missing`: the file always stores exactly three
  question/answer pairs (`Innvalues.cpp:64-74`; `protocol.xml:72`); the
  canonical list allows 0..3 so the layout uses `array count = 3
  pad_missing = true` and writes empty strings for missing pairs
  (`inns.toml:256-264`; `codec.rs:1521-1536`; `docs/schema.md:253`).
  `alternate_spawn_level` is a char whose value selects an alternate spawn
  when non-zero and `<= player level` (`protocol.xml:59-68`;
  `Innvalues.cpp:134-139`). `spawn_x`/`sleep_x`/`alternate_spawn_x` and their
  y values are EO chars (0..252). Questions are sent to the client separated
  by 0xFF break bytes (`Innvalues.cpp:142-154`; client
  `../eo-verity/client/game-0.3.29k/Packetproces.cpp:2847-2858`), a packet
  encoding, not a file encoding.

#### 2.5.5 Talk — `pub/ttd001.etf`

- Header: `ETF` only (`../eo-verity/server/src/game/Npcvalues.cpp:181-183`;
  `../eolib-rs/eo-protocol/xml/pub/server/protocol.xml:212-216`; preset
  `crates/eostudio-core/presets/0.3.x/talk.toml:65-66`).
- Record body (`protocol.xml:194-210`; `Npcvalues.cpp:184-196`; preset
  `talk.toml:68-86`): `npc_id` S; `rate` C; `messages_count` C;
  `messages[messages_count]` repeated `{ message_length C;
  message string[message_length] }`.
- Narrower range: `rate` is a percentage 0..100 (`Npcvalues.cpp:231-248`;
  `protocol.xml:205-207`), stored as a `char` (capacity 252). The preset
  declares capacity bound and documents the 0..100 meaning
  (`talk.toml:39-50`).

### 2.6 Deep `serv_*.epf` files

Deep server pubs are the official EoPub editor's `serv_*.epf` exports (the
loader reference `../reoserv/src/utils/load_*_file.rs` prefers `serv_*.epf`
over the vanilla pub). They share a 10-byte header:
3 raw magic bytes, `checksum_1` S, `checksum_2` S, record count S, version
C (`../reoserv/src/utils/load_shop_file.rs:88-102`,
`load_skill_master_file.rs:82-96`, `load_drop_file.rs:64-78`,
`load_inn_file.rs:101-115`, `load_talk_file.rs:62-76`). The header values are
otherwise unused by the loader; EO Studio carries the checksums and version in
the project and recomputes the count (`crates/eostudio-formats/src/codec.rs:960-1008`).
There are **no** `serv_*.epf` files for items, NPCs, spells or classes:
The EoPub client data uses the vanilla `dat001.eif`, `dtn001.enf`, `dsl001.esf` and
`dat001.ecf` pubs through eolib (`../reoserv/src/utils/load_item_file.rs:110-121`,
`load_npc_file.rs:90-101`, `load_spell_file.rs:104-115`,
`load_class_file.rs:78-89`), so their schema has only a `vanilla` layout.

#### 2.6.1 Shops — `serv_shops.epf`

- Header magic `ESF` (`load_shop_file.rs:88`). Record body
  (`load_shop_file.rs:103-155`; preset
  `crates/eostudio-core/presets/0.3.x/shops.toml:178-253`):
  `behavior_id` S; `name_length` C; `name` string[name_length];
  `min_level` S; `max_level` S; `class_requirement` C; `trades_count` S;
  `crafts_count` C; `trades[trades_count]` `{ item_id S, buy_price T,
  sell_price T, max_amount C }`; `crafts[crafts_count]` `{ item_id S,
  ingredients[4] { item_id S, amount C } }`.
- Difference from vanilla: `min_level` and `max_level` are `short` instead of
  `char` (`shops.toml:214-221`; `load_shop_file.rs:111-112`).

#### 2.6.2 Skill masters — `serv_trainers.epf`

- Header magic `ETF` (`load_skill_master_file.rs:82`; preset comment
  `skill_masters.toml:155-157`; docs `docs/schema.md:682-687`). Record body
  (`load_skill_master_file.rs:97-135`; preset
  `skill_masters.toml:179-226`): `behavior_id` S; `name_length` C;
  `name` string[name_length]; `min_level` S; `max_level` S;
  `class_requirement` C; `skills_count` S; `skills[skills_count]` `{ skill_id
  S, level_requirement S, class_requirement C, price T, skill_requirements[4]
  S, str_requirement S, int_requirement S, wis_requirement S, agi_requirement
  S, con_requirement S, cha_requirement S }`.
- Differences from vanilla: magic `ETF`; `min_level`/`max_level`/`level_requirement`
  are `short`; `price` is `three` (vanilla is `int`); the INT/WIS wire order
  is `int_requirement` then `wis_requirement`, opposite vanilla
  (`skill_masters.toml:208-225`; `load_skill_master_file.rs:115-130`;
  `docs/schema.md:688-700`).

#### 2.6.3 Drops — `serv_drops.epf`

- Header magic `EDF` (`load_drop_file.rs:64`). Record body
  (`load_drop_file.rs:79-102`; preset `drops.toml:71-112`): `npc_id` S;
  `drops_count` S; `drops[drops_count]` `{ item_id S, min_amount T,
  max_amount T, rate S }`.
- Scale: the EoPub loader reads `rate` as `floor((short as f32) / 10_000 * 64_000)`
  (`load_drop_file.rs:92`), i.e. stored units are 1/10000 while canonical
  drop rate units are 1/64000. The layout wraps the short in
  `scale = { numerator = 5, denominator = 32 }`: canonical `v` is encoded as
  `round(v * 5 / 32)` and decoded as `floor(stored * 32 / 5)`
  (`drops.toml:110-111`; `crates/eostudio-core/src/schema/model.rs:732-743`;
  `codec.rs:549-583`, `1274-1310`). This is the only scaled encoding in the
  surveyed files.

#### 2.6.4 Inns — `serv_inns.epf`

- Header magic `EID` (`load_inn_file.rs:101`). Record body
  (`load_inn_file.rs:116-152`; preset `inns.toml:266-357`): `behavior_id` S;
  `name_length` C; `name` string[name_length]; `sleep_cost` T;
  `sleep_map` S; `sleep_x` C; `sleep_y` C; `spawn_map` S; `spawn_x` C;
  `spawn_y` C; `alternate_spawn_level` S; `alternate_spawn_map` S;
  `alternate_spawn_x` C; `alternate_spawn_y` C; `questions_count` C;
  `questions[questions_count]` `{ question_length C; question
  string[question_length]; answer_length C; answer
  string[answer_length] }`.
- Differences from vanilla: a three-byte sleep cost (read and discarded by
  the loader, canonical field `sleep_cost`, absent in vanilla); sleep
  coordinates precede spawn coordinates; `alternate_spawn_level` is a
  `short`; a `questions_count` char precedes the variable question list
  instead of vanilla's fixed three pairs (`inns.toml:302-356`;
  `load_inn_file.rs:125-149`). The loader only fills up to `min(count, 3)`
  question records (`load_inn_file.rs:139-149`), while the schema list is
  bounded 0..3 (`inns.toml:186-198`).

#### 2.6.5 Talk — `serv_chats.epf`

- Header magic `ETF` (`load_talk_file.rs:62`). Record body
  (`load_talk_file.rs:77-96`; preset `talk.toml:88-133`): `npc_id` S;
  `reserved_talk_byte` C; `rate` C; `messages_count` C;
  `messages[messages_count]` `{ message_length C; message
  string[message_length] }`.
- Difference from vanilla: an extra reserved char between `npc_id` and
  `rate`, read and discarded by the loader (`load_talk_file.rs:83`;
  `talk.toml:111-121`). The canonical model has `reserved_talk_byte` as a
  reserved int field (`talk.toml:27-37`).

## 3. Non-record formats

### 3.1 EMF maps

- Header (46 bytes): `EMF` (3 raw bytes); `rid[0]` S; `rid[1]` S; `name` fixed
  24-byte EMF encoded string, padded and terminated with 0xFF; `map_type` C;
  `timed_effect` C; `music_id` C; `music_control` C; `ambient_sound_id` S;
  `width` C; `height` C; `fill_tile` S; `map_available` C (bool, non-zero);
  `can_scroll` C (bool, non-zero); `relog_x` C; `relog_y` C;
  `reserved_header_byte` C (`crates/eostudio-formats/src/emf.rs:22-30`,
  `105-129`, `236-271`, `418-457`; `../eolib-rs/eo-protocol/xml/map/protocol.xml:162-180`;
  `../eo-verity/server/src/game/Mapcontrol.cpp:876-900`;
  `../eo-verity/client/game-0.3.29k/Mapprotection.cpp:161-182`). The server
  adds 1 to stored width/height on load (`Mapcontrol.cpp:879-880`), and the
  client loops inclusively to the stored values (`Mapprotection.cpp:168-169`;
  `docs/fields.md:588-589`). `map_available` is the client's minimap setting
  and `can_scroll` is the no-teleport / item-use restriction
  (`Mapprotection.cpp:189-196`; `docs/fields.md:591-592`).
- File structure has no record count; it is one map document with these
  sections in order, each count an EO `char` (0..252):
  1. `npcs_count` C; `npcs[npcs_count]` repeated `{ x C, y C, id S,
     spawn_type C, spawn_time S, amount C }` (8 bytes each;
     `emf.rs:273-285`; `map/protocol.xml:76-83`;
     `Mapcontrol.cpp:910-947`).
  2. `legacy_door_keys_count` C; `legacy_door_keys[...]` repeated `{ x C, y C,
     key S }` (4 bytes; `emf.rs:287-296`; `map/protocol.xml:85-89`;
     `Mapcontrol.cpp:948-958`).
  3. `items_count` C; `items[...]` repeated `{ x C, y C, key S, chest_slot C,
     item_id S, spawn_time S, amount T }` (12 bytes; `emf.rs:298-311`;
     `map/protocol.xml:91-99`; `Mapcontrol.cpp:959-973`).
  4. `tile_spec_rows_count` C; rows repeated `{ y C, tiles_count C,
     tiles[tiles_count] { x C, tile_spec C } }` (`emf.rs:313-325`, `992-1007`;
     `map/protocol.xml:117-128`; `Mapcontrol.cpp:974-1020`).
  5. `warp_rows_count` C; rows repeated `{ y C, tiles_count C,
     tiles[tiles_count] { x C, destination_map S, destination_x C,
     destination_y C, level_required C, door S } }` (`emf.rs:327-344`;
     `map/protocol.xml:130-141`; `Mapcontrol.cpp:1021-1045`). The warp is a
     nested struct inside each tile.
  6. Nine fixed graphic layers, in order ground, objects, overlay,
     down_wall, right_wall, roof, top, shadow, overlay2; each layer is
     `{ rows_count C, rows[rows_count] { y C, tiles_count C,
     tiles[tiles_count] { x C, graphic S } } }` (`emf.rs:346-363`;
     `map/protocol.xml:143-160`, `185-196`; client layer order
     `Mapprotection.cpp:308-436`; `docs/rendering/map.md:692-716`). There is
     no layer count on disk: the nine layers are fixed in file order
     (`emf.rs:26`, `346-348`; `map/protocol.xml:191-196`).
  7. `signs_count` C; signs repeated `{ x C, y C, string_data_length S,
     string_data EMF encoded string of string_data_length - 1 bytes,
     title_length C }` (`emf.rs:365-390`, `523-551`; `map/protocol.xml:109-115`;
     `Mapprotection.cpp:435-450`). The client reads `string_data_length` bytes
     (including the trailing `title_length` byte) as one encoded string and
     interprets the first decoded byte as the title length
     (`Mapprotection.cpp:442-447`; `Sys_mouse.cpp:3261-3271`); EO Studio's
     codec models the protocol split and preserves a raw fallback when the
     split is not lossless (`emf.rs:685-717`, `846-868`;
     `crates/eostudio-core/src/map.rs:146-168`). The stored length is one
     greater than the text byte length (`emf.rs:371-382`, `534-550`); there
     is no generic "length + offset" support in today's record layout.
- Row-sparse encoding: every row section is a three-level sparse list:
  outer count, then per-row `y` and inner count, then per-tile `(x, value)`
  entries. All counts/y/x/value are EO chars except the tile value, which is
  `short` for warps graphically (`warp` is a struct) and `char` for tile
  specs. Empty rows/cells are omitted; the client fills default ground with
  `fill_tile` (`Mapprotection.cpp:183-188`). The file ends after signs; any
  trailing byte is an error (`emf.rs:392-399`).
- Narrower ranges: `map_type` is `MapType` (0 normal, 3 PK;
  `map/protocol.xml:3-6`); `timed_effect` 0..6 (`:8-17`); `music_control`
  0..6 (`:19-28`); `tile_spec` 0..36 (`:30-74`); booleans are stored as
  EO char where non-zero means true (`emf.rs:972-974`); `width`/`height`,
  coordinates and counts are EO chars 0..252 (`emf.rs:957-989`); `fill_tile`
  and graphic ids are EO shorts; item `amount` is `three`; warp
  `destination_map` is a short and `door`/chest keys are shorts. The 7
  non-numeric variant maps (`00005christmas.emf`, etc.) are passthrough
  (D36; `crates/eostudio-formats/src/vanilla.rs:250-261`,
  `M0-survey.md:122-123`).

### 3.2 EDF — client text files (`data/datNNN.edf`)

- No binary header; the file number selects the meaning and encoding:
  dat001 credits (plain CP1252 lines, no trailing CRLF in the reference
  data), dat002 credits check (plain CP1252 `DAT001.ID{size*3013-11:145:
  aeo_count:size*21}`, generated from dat001 on export and never stored as
  an editable table), dat003 word filter (whole-file scramble divisor 26,
  then `:`-terminated words edited as a list), dat004 song names and
  dat005..dat012 English/Dutch/Swedish/Portuguese dialog and UI texts
  grouped into two schema-defined multilingual documents (per-line scramble
  divisor 7; dialog texts are title/message pairs, line `2*id-2` and
  `2*id-1`, `../eo-verity/client/game-0.3.29k/Stringunit.cpp:68-83`)
  (`../eo-verity/client/game/Datafile.h:4-19`;
  `../eo-verity/client/game/Ctrl_credits.cpp:59-110`, `141-180`;
  `../eo-verity/client/game-0.3.29k/Packetcontrols.cpp:52-79`;
  `../eo-verity/client/game-0.3.29k/Stringunit.cpp:44-120`;
  `crates/eostudio-formats/src/edf.rs:1-12`, `108-127`).
- Encoding model: `EdfFile { encoding, lines, trailing_newline }`;
  `Plain` splits bytes on CRLF and decodes CP1252 per line;
  `LineScramble(divisor)` unscrambles each CRLF-delimited line then decodes
  CP1252; `WholeFileScramble(divisor)` unscrambles the entire file first,
  then splits CRLF and decodes CP1252 (`edf.rs:30-106`). Encoding reverses
  each step and preserves CRLF layout and the trailing newline (`edf.rs:89-105`).
  dat013 (captcha) is listed in `Datafile.h:18` but absent from the 0.0.28
  test data and unmapped (`edf.rs:108-127`; `M0-survey.md:185`).
- This is a file-level text transform, not a record layout; the byte
  transform lives in `edf.rs`, while the tables' titles, encodings, list
  layouts, derived credits-check rule and language groups are declared in the
  project's `schema/strings.toml` (`docs/schema.md`).

### 3.3 EHF — help pages (`help/*.ehf`)

- No binary header: a page is a Windows-1252 CRLF text file, each line
  optionally carrying one angle-bracket tag. The parser stores
  `{ prefix, tag: Option<String>, text }` and `trailing_newline` so unknown
  or misspelt tags (for example `<Bold>` and `<normal noicom>` in reference
  data) and untagged lines round-trip byte-for-byte (`crates/eostudio-formats/src/ehf.rs:1-29`,
  `84-144`; `../eo-verity/client/game-0.3.29k/Ctrl_help.cpp:110-172`;
  `M0-survey.md:199-224`). The client splits the raw tag at the first space:
  `bold`, `newline`, `title`, `normal`, `link <target>`, with a `noicon`
  argument hiding the icon (`Ctrl_help.cpp:132-163`). It is a fixed text
  codec in code.

### 3.4 EOSERV INI and data files (text mappings)

EOSERV (`../etheos`) stores server configuration and several game tables as
INI-style text. The generic parser is not section-based:

- Lines are trimmed; blank lines and lines starting with `#` are ignored; a
  line without `=` is ignored; key is the text before the first `=`, trimmed
  on the right, value is after `=`, trimmed on the left
  (`../etheos/src/config.cpp:47-84`). Keys `REQUIRE`, `INCLUDE` and
  `INCLUDE_NOWARN` recursively read another file (`config.cpp:86-111`).
  Backslash escapes `\t`, `\r`, `\n`, `\\` are expanded in values
  (`config.cpp:114-135`). Values are stored as strings in an unordered map
  keyed by case-sensitive key; duplicate keys overwrite (last wins)
  (`config.cpp:137`, `144-155`).
- Values convert lazily through `util::variant`:
  - integers and floats go through `util::tdparse`, which parses decimal
    numbers with optional units: `s` seconds, `m` minutes, `ms` milliseconds,
    `%` percentage (stored as `/100`), `k` thousand, `h` hours, `d` days;
    unknown characters are ignored (`../etheos/src/util.cpp:121-199`;
    `../etheos/src/util/variant.cpp:77-131`).
  - booleans accept `yes`, `true`, `enabled` (case-insensitive) or any
    non-zero integer; strings are compared/converted through
    `variant::GetBool` (`variant.cpp:167-198`).
  - `to_int`/`to_float` are variant casts (`util.cpp:201-234`).
- Comma-separated lists use `util::explode(',', value)`, which splits on
  commas and preserves surrounding spaces (`util.cpp:87-119`); callers parse
  each piece with `to_int`/`to_float` or `trim`.
- Data mappings (all text keys/values):
  - `data/drops.ini`: `npc_id = item,min,max,rate, item,min,max,rate, ...` in
    groups of 4; rate is a percentage float; multiple groups per line
    (`../etheos/data/drops.ini:1-16`;
    `../etheos/src/npc_data.cpp:49-93`). The schema mapping is a flat list of
    4-field tuples per NPC, with a float percentage rate (not the 1/64000
    binary rate).
  - `data/shops.ini`: `Version = 1|2` (default 1); `id.name = name`;
    `id.trade = item,buy,sell, ...` in groups of 3;
    `id.craft = item,ing1,amt1,...,ing4,amt4` in groups of 9 (four fixed
    ingredient pairs) (`../etheos/data/shops.ini:1-30`;
    `../etheos/src/npc_data.cpp:95-178`). Version 1 keys by NPC id, version 2
    keys by `ENF().vendor_id` (the ENF behavior/vendor id at bytes 10-11;
    `../etheos/src/eodata.cpp:201`).
  - `data/skills.ini`: `Version = 1|2`; `id.name = name`;
    `id.learn = spell,cost,levelreq,classreq,spellreq1..4,str,int,wis,agi,con,cha`
    in groups of 14 (`../etheos/data/skills.ini:1-25`;
    `../etheos/src/npc_data.cpp:180-234`). Version 1/2 selects NPC id or ENF
    vendor id. Note textual order is `str,int,wis`, while the original wire
    sends `str,wis,int` (`docs/schema.md:698-700`).
  - `data/home.ini`: `Version = 1|2`; per-home keys
    `name.name`, `name.location = map,x,y`, `name.sleep = map,x,y`,
    `name.innkeeper = vendor_id`, `name.question[1-3] = text`,
    `name.answer[1-3] = text`; `level.N = home` and `race.N = home` map
    homes to level tiers and races (`../etheos/data/home.ini:1-43`;
    `../etheos/src/world.cpp:1000-1086`;
    `../etheos/src/npc_data.cpp:236-296`). Questions/answers are exactly
    three (indexes 1..3) and are attached to the innkeeper's home; the
    original warns when the count is not 3 (`npc_data.cpp:273-293`).
  - `data/speech.ini`: `id.frequency` (duration, e.g. `60s`), `id.chance`
    (percentage, e.g. `90%`), `id.speech.N` (phrase strings, numbered from 1)
    (`../etheos/data/speech.ini:1-23`;
    `../etheos/src/npc_data.cpp:298-310`).
  - `data/arenas.ini`: `id.enabled` (bool), `id.time`, `id.block`,
    `id.spawns = sx,sy,dx,dy, ...` in groups of 4 (`../etheos/data/arenas.ini:1-23`;
    `../etheos/src/map.cpp:389-410`). This table is a v1 non-goal for project
    data, but the textual shape is listed for completeness.
  - `data/formulas.ini`: `key = <whitespace-separated RPN expression>` for
    `hp`, `tp`, `sp`, `weight`, `hit_rate`, `damage`,
    `class.<id>.{damage,accuracy,evade,defence}`; comments with `#` and blank
    lines are ignored (`../etheos/data/formulas.ini:1-66`;
    `crates/eostudio-core/src/eoserv_formulas.rs:1-11`, `368-386`). This is
    the only EOSERV data file EO Studio currently converts (parser/export at
    `eoserv_formulas.rs:368-465`); the other INI tables remain source
    mappings for the schema editor/importer.
  - `config/*.ini`: `Key = value` options with the same parser, using
    percentages/durations/booleans and comma-separated lists, e.g.
    `config/rates.ini:9-17`, `49-58`, `config/limits.ini:10-71`,
    `config/extra.ini:15-53`, `config/npc.ini:7-38`,
    `config/files.ini:7-63`. The client's `config/setup.ini` is a different
    per-user format (sections, `Key=Value`, `#` comments, no spaces,
    uppercase, `ON`/`OFF` letters) and is deliberately skipped/passthrough by
    EO Studio (`crates/eostudio-formats/src/client.rs:6-8`, `330`, `388-392`;
    `../eo-verity/docs/client/SETUP_INI.md:44-56`).

### 3.5 EGF — PE resources (only as far as a schema could describe)

EGF is a 32-bit Windows PE DLL holding `RT_BITMAP` (type 2) resources whose
data are packed DIBs; it is rebuilt as a minimal resource-only PE on export,
never byte-copied (`docs/egf.md:1-46`, `133-198`;
`crates/eostudio-egf/src/pe.rs:1-40`). Its encodings are not EO encodings:

- **PE headers**: DOS `MZ` at 0, `e_lfanew` at `0x3C` (u32 LE), `PE\0\0`,
  COFF header (machine u16, section count u16, optional header size u16,
  timestamp u32, symbol table/pointers), optional header (magic `0x10B` PE32
  or `0x20B` PE32+, entry point u32, data directories array of eight-byte
  `(rva u32, size u32)` entries), section table of 40-byte entries (8-byte
  name, virtual size u32, virtual address u32, raw size u32, raw offset u32,
  characteristics u32) (`crates/eostudio-egf/src/pe.rs:290-467`;
  `docs/egf.md:153-198`; `../eo-verity/client/tools/assets/Egf.cpp:39-89`).
  Values are native little-endian u16/u32/i32 fields, not EO numbers; fixed
  offsets and alignment are part of the format (`docs/egf.md:155-198`).
- **Resource tree**: three levels type → id/name → language. Each directory
  is `{ characteristics u32, time/date u32, major/minor u16, named count u16,
  id count u16, entries[named+ids] { key u32, target u32 } }` in little
  endian (`pe.rs:640-684`; `Egf.cpp:91-123`). The high bit of a key or target
  is a flag: in a key, `0x80000000` set means the low 31 bits are an offset to
  a UTF-16LE name (`u16 length` then `length` u16 code units); clear means a
  numeric id; in a target, set means a subdirectory offset, clear means a
  resource data entry (`pe.rs:17-20`, `96-115`, `645-705`, `773-789`;
  `Egf.cpp:169-224`). A data entry is `{ data_rva u32, size u32, code_page
  u32, reserved u32 }`; resource data is mapped through the section table and
  the root resource directory is data directory index 2 (`pe.rs:19-20`,
  `470-543`, `767-789`). This involves bit fields/tagged pointers and nested
  arrays with counts not present in EO data.
- **Packed DIB (`RT_BITMAP` payload)**: `BITMAPINFOHEADER` begins at the
  resource start; `biSize` is u32 LE and accepts 40, 52, 56, 108 or 124;
  fields are `biWidth i32`, `biHeight i32` (negative = top-down), `biPlanes
  u16`, `biBitCount u16` (only 16/24/32), `biCompression u32` (`BI_RGB = 0`
  or `BI_BITFIELDS = 3`), `biSizeImage u32`, `biXPelsPerMeter i32`,
  `biYPelsPerMeter i32`, `biClrUsed u32`, `biClrImportant u32`; `BI_BITFIELDS`
  carries red/green/blue (`u32` each, and alpha for V3+) channel masks after
  the header (`crates/eostudio-egf/src/bitmap.rs:1-7`, `24-27`, `395-507`,
  `524-559`). Pixel rows are bottom-up or top-down with `stride = ceil(width
  * bit_depth / 8)` rounded up to a 4-byte boundary; there is no
  `BITMAPFILEHEADER`; optional color tables/masks are indexed by header size
  and `biClrUsed` (`bitmap.rs:463-560`, `638-773`). The writer canonicalises
  to 40-byte or 56-byte headers, bottom-up rows, zero DPI/padding/color fields
  (`bitmap.rs:638-773`; `docs/egf.md:110-131`).
- A future schema could describe the PE directory as fixed-offset fields,
  little-endian integer sizes, a 3-level tagged-pointer resource tree, a
  byte array resource, and a DIB header/pixel format; today's schema language
  has none of those (no non-EO integer encoding, no fixed-offset/alignment
  placement, no tagged bit fields, no `u16`/`u32` raw scalars, no
  per-format DIB dimensions). DESIGN §4.8 keeps EGF fixed in code (`docs/schema.md:3-11`;
  DESIGN.md §4.8), so this section is only the boundary of what a schema
  would need.

## 4. Encoding support matrix

Status is against today's layout language (`crates/eostudio-core/src/schema/model.rs:588-810`;
`docs/schema.md:228-336`), not against the fixed EDF/EHF/EGF codecs.
“Needs” is a proposed schema syntax sketch for M5/M7; all examples are
illustrative, not yet accepted syntax.

| Encoding | Today | What the schema language would need (sketch) | Files that need it |
|---|---|---|---|
| EO numbers `char`, `short`, `three`, `int` (EO base-253, `0..=252/64008/16194276/4097152080`) | **yes** — `encoding = "char"`, `"short"`, `"three"` or `"int"` in header/record items; exact-width validation | Nothing; keep as is. Header items already use `checksum`/`record_count`/`version` roles | EIF, ENF, ESF, ECF, all Vanilla pubs, all Deep pubs, EMF (M7) |
| Raw `byte` (`0..=255`) | **yes** — `encoding = "byte"` | Nothing | No surveyed pub/map field; EGF raw bytes (fixed code); future reserved bytes |
| Windows-1252 text + CRLF/lone-line preservation | **yes** for record strings (lossless CP1252 mapping, `codec.rs:646-648`, `1239-1261`); **no** as a schema-declared text-format property for line files | Add an optional file/document `text_encoding = "cp1252"` and `line_ending = "crlf"` or `"lf"`; today fixed in `eostudio-core/src/text.rs` and EDF/EHF codecs | All binary strings; EDF, EHF (fixed codecs); EOSERV INI (if edited as text) |
| Fixed-width padded string (`length`, `pad`) | **yes** — `fixed_string { length = 24, pad = 0xff }`, trailing pad stripped (`codec.rs:649-681`, `1432-1468`) | Nothing for plain strings. EMF's padded field additionally needs the encoded-string transform below | EMF map name (24-byte `0xFF` pad + encoded); none of EIF/ENF/ESF/ECF/pub/Deep (their strings are length-prefixed) |
| Length-prefixed string with `char`/`short` length | **yes** — `string { prefix = "char" }` or `{ prefix = "short" }`, or a named `length` item (`codec.rs:592-648`, `1382-1431`) | Nothing | Pub names, inn questions/answers, talk messages, Deep names/messages; EMF sign needs the offset row below |
| EMF sign's `short` stored length = byte count + 1 (`offset = -1` in protocol) | **no** — no length offset/annotation | Add `length_offset = 1` (or `prefix_offset = 1`) to `string`/`prefix` (and the corresponding `length` item), with validation against `max_length`. Sketch: `{ field = "string_data", encoding = "string", prefix = "short", length_offset = 1, encoded = "emf" }` | EMF signs only |
| Length-prefixed array / list with count from earlier field | **yes** — `array { count = "<length-name>", items = [...] }`; length items are scoped to record/struct/array-element item lists (`model.rs:744-762`; `docs/schema.md:245-263`) | Nothing; intended for EMF row counts too, except map-document layout below | EIF/ENF/ESF/ECF (count header only), shops, skill masters, drops, inns (Deep), talk, EMF rows/tiles |
| Fixed-count array (`count = n`) | **yes** — exact match with list `min_items`/`max_items`; `pad_missing = true` for shorter canonical lists (`model.rs:800-811`; `docs/schema.md:253`) | Nothing | Shops craft ingredients (4), skill master `skill_requirements` (4), inns questions (3, `pad_missing`), EMF 9 graphic layers (fixed array of 9) |
| Nested struct | **yes** — `struct { items = [...] }` and struct elements inside arrays (`model.rs:760-762`; `codec.rs:742-771`, `800-825`) | Nothing; needed for EMF warps inside warp-row tiles and for map entity rows | Shops trades/crafts/ingredients, skill master skill rows, drops rows, inns questions, talk messages, EMF rows/warps |
| File header: magic + checksum(s)/record count/version | **yes** for pub headers (`header.magic`, header items `role = "checksum"`, `"record_count"` or `"version"`, scalar `encoding`; `model.rs:596-623`; `codec.rs:423-469`, `960-1008`) | Keep for EIF/ENF/ESF/ECF and Deep. Map/document layouts need a single-document mode (below), not a record count | EIF/ENF/ESF/ECF, Deep pubs; EMF has magic/checksum/map fields but no record count |
| Scaled integer | **yes** — `scale = { numerator, denominator }` on scalar `int`; decode floor, encode round (`model.rs:732-743`; `codec.rs:549-583`, `1274-1310`) | Nothing | Deep `serv_drops.epf` rate (`5/32`), potentially any Deep/EOSERV unit conversion |
| Bounds narrower than encoding capacity (`min`/`max`, enum value ranges, string `max_length`, list `min_items`/`max_items`) | **yes in the model/codec** — bounds are validated against capacity only when they exceed it (`parse.rs:2312-2341`), and every decode/encode checks field bounds (`codec.rs:848-850`, `902-922`, `1321-1326`). Preset convention currently requires capacity bounds (`docs/schema.md:278-287`) | Keep independent bounds; M5 must show storage capacity separately from semantic range and not force `max = encoding.max`. Add semantic bounds to presets/docs for `talk.rate` 0..100, `drops.rate` 0..64000, `stat_group` 0..3, map coords 0..252, etc. (or role-level validation where appropriate) | All records and maps; examples: talk `rate`, drop `rate`, class `stat_group`, EMF coordinates/counts, map enum fields |
| Enumerated integer values | **yes** — `[enums.<Name>]` + `type = "enum"` + scalar layout; codec validates known variant (`model.rs:138-177`; `codec.rs:864-886`, `1333-1357`; `docs/schema.md:29`) | Nothing; enum attributes/flags handled by other M4.9 tasks | EIF types/special/element/size, ENF NpcType/Element, ESF nature/type/element/target, ECF coercion, EMF map type/effect/music control/tile spec_tile |
| Boolean stored as EO char/short where **non-zero** is true, preserving other values | **partly** — `FieldType::Bool` exists but codec only accepts 0/1 (`codec.rs:852-862`); EMF's `emf.rs:972-974` accepts any non-zero; ENF `boss`/`child` store arbitrary shorts | Add `FieldType::Bool` with `truthiness = "nonzero"` (decode any non-zero as true, encode 1/0) or keep as `int` with checkbox widget for lossless arbitrary values. Sketch: `{ name = "map_available", type = "bool", ... }` plus layout `{ field = "map_available", encoding = "char", bool_mode = "nonzero" }`; for ENF keep `int` + `widget = "checkbox"` as today | EMF `map_available`, `can_scroll`; ENF `boss`/`child` (preserve non-0/1); EOSERV booleans (text) |
| EMF encoded string (`DeobfuscateString`: reverse + mirror bytes 34..125 by position/parity) with `0xFF` pad/terminator | **no** — layout has only plain `string`/`fixed_string`; EMF codec does the transform in code (`emf.rs:1088-1127`) | Add `encoded = "emf"` (or `encoded_string`) modifier with `pad`, `terminator = 0xff`, and encoded-length semantics; it should compose with fixed-length (`length = 24`) and short prefix (`prefix = "short", length_offset = 1`). Sketch: `{ field = "name", encoding = "fixed_string", length = 24, pad = 0xff, encoded = "emf" }` and `{ field = "sign.string_data", encoding = "string", prefix = "short", length_offset = 1, encoded = "emf" }` | EMF map name and EMF sign `string_data` (M7) |
| EDF text transform (`Plain`, per-line `scramble(7)`, whole-file `scramble(26)`), Windows-1252 CRLF lines | **no** (`edf.rs` fixed codec; `EdfEncoding` chosen by filename `datNNN`) | If schema-described: file/document kind `lines`, `text_encoding = "cp1252"`, `line_ending = "crlf"`, `transform = "none"` or `{ scope = "line" or "file", divisor = n }`, `trailing_newline` metadata. Likely keep fixed in code per DESIGN §4.8 | EDF dat001..dat012 (dat013/captcha unmapped) |
| EHF tagged text lines | **no** (`ehf.rs` fixed codec) | File/document kind `lines`, `text_encoding = "cp1252"`, `line_ending = "crlf"`, optional `tagged = "ehf"` markup with `prefix/tag/text` preservation | EHF help pages (fixed codec) |
| Break-separated / 0xFF-delimited strings | **no** (and not needed by file formats) | If packets ever become schema-described, add `separator = 0xff` / `delimited = true` string or array syntax; not required for M5/M7 | None of the surveyed files (protocol packets only: inn questions, shop/trainer packets, etc.; `Innvalues.cpp:142-154`, `Learnvalues.cpp:155-185`, `Shopvalues.cpp:268-311`) |
| Row-sparse map layers (outer count, `y`, inner count, `x`, value; 9 fixed layers) | **partly** — nested arrays + local `length` items can express a row as a struct list with row count char and tile count char (`model.rs:744-762`; `codec.rs:682-826`), and `array count = 9` is fixed; but maps are single-file documents, not repeated records, and there is no document layout / EMF encoded string | Add a **single-document** layout mode (`file = "single"` or `records = 1`, with explicit file fields instead of record repetition), plus a `row_sparse` shorthand or the explicit nested `array` form. Sketch: `{ field = "graphic_layers", encoding = "array", count = 9, items = [{ field = "rows", encoding = "array", count = "char", length_name = "rows_count", items = [{ field = "y", encoding = "char" }, length `tiles_count` char, { field = "tiles", encoding = "array", count = "tiles_count", items = [{ field = "x", encoding = "char" }, { field = "graphic", encoding = "short" }] }] }] }` — or `encoding = "row_sparse", count = "char", y = "char", tiles = { count = "char", items = [...] }` | EMF tile-spec rows, warp rows, 9 graphic layers (M7) |
| Deep-scaled numbers | **yes** — see `scale` row | Nothing | Deep drops only |
| Little-endian raw integers (`u16`/`u32`/`i32`), fixed offsets/alignment, UTF-16LE length-prefixed strings | **no** — schema scalars are EO numbers or raw `byte`; no non-EO endian widths, offset placement or UTF-16 | Only if EGF/PE is ever schema-described: `encoding = "u16le"`, `"u32le"` or `"i32le"`, `align = n`, `offset = n`, `utf16_string`; otherwise keep EGF fixed in code | EGF PE headers, resource tree, DIB headers (fixed code in `eostudio-egf`; §3.5) |
| Bit fields / tagged pointers (PE resource key/target high bit, PE flags) | **no** | Only if EGF is schema-described: `bit = 31` flag / `u32` bit-field syntax; not needed for EO records or maps | EGF resource tree (`pe.rs:17-20`, `96-115`, `645-705`); fixed code today |
| EOSERV INI/data text mapping: `key = value`, `#` comments, `\` escapes, `REQUIRE`/`INCLUDE`, comma-separated tuples, percent/duration/bool values, versioned keys | **no** (only `formulas.ini` RPN conversion exists in `eoserv_formulas.rs:368-465`) | Add a text-mapping layer separate from binary layouts: file kinds `ini`/`csv`, `key_template = "{id}.trade"`, `value = { encoding = "list", separator = ",", columns = [...], stride = 3 }`, value formats `{ kind = "percent", "duration", "bool", "int" or "float" }`; comments/blank lines/duplicate keys/round-trip preservation. Formulas can stay RPN text | EOSERV `data/{drops,shops,skills,home,speech,arenas,formulas}.ini` and `config/*.ini`; client `setup.ini` is skipped/passthrough |

## 5. Recommendations

### 5.1 For M5 (schema editor)

1. **Keep the current layout primitives, and treat EMF encoded strings as a
   first-class modifier, not a separate codec.** Add `encoded = "emf"` to
   `string`/`fixed_string` with explicit `length_offset` (EMF signs use
   `short` stored length = byte count + 1) and `pad`/`terminator` (`0xFF`).
   This keeps one layout engine for records and maps and validates that an
   encoded string's `max_length` accounts for the encoded byte length and the
   trailing sign `title_length` char.
2. **Make semantic bounds distinct from storage capacity.** The model already
   accepts `min`/`max` inside the encoding capacity (`parse.rs:2321-2341`),
   and the codec enforces them (`codec.rs:848-850`, `1321-1326`), but the
   preset convention and its core test demand exact capacity bounds
   (`docs/schema.md:278-287`). M5 should show both “valid range” and
   “storage capacity” in the field inspector, allow a narrower range (for
   `talk.rate` 0..100, `drops.rate` 0..64000, `stat_group` 0..3, coordinates
   0..252, bool/non-zero fields), and avoid widening bounds just to satisfy a
   capacity test. Do not force custom-schema fields to use capacity bounds.
3. **Expose boolean truthiness.** Today `FieldType::Bool` round-trips only
   0/1 (`codec.rs:852-862`) while EMF treats any non-zero char as true
   (`emf.rs:972-974`) and ENF `boss`/`child` are stored as shorts with
   non-zero semantics (`Npcvalues.cpp:299-300`, `M4.9.md`). Give bool a
   `nonzero = true` layout option and retain the existing `int` + checkbox
   pattern for fields whose non-0/1 values must survive.
4. **Length/count items should support modifiers and local scoping.** Keep
   the existing single-consumer, local-scope length model (`docs/schema.md:255-263`),
   which already covers all pub counts and nested arrays. Add an optional
   `offset`/`adjust` on a length item or prefix so EMF sign lengths
   (`stored = bytes + 1`) are expressible without a special case. State clearly
   that an array element’s length item is scoped to that element (needed for
   EMF rows).
5. **Header editing and carried metadata.** The schema editor should show
   pub headers as magic + ordered header items (two checksum/rid shorts,
   count, version) and distinguish “carried checksum” (preserved, not
   recomputed) from “derived count” (`codec.rs:960-1008`; `vanilla.rs:157-176`).
   The map schema will need the same header concept extended to map fields
   (name and 46-byte header), not only record-count headers.
6. **Do not model EOSERV INI as binary record layout.** Build a separate
   text-mapping descriptor (or keep INI import/export role-driven) for
   `key = value`, tuple lists, percentages/durations/booleans and versioned
   keys. The editor should preserve comments, order and escapes on round-trip
   the way `config.cpp:47-137` defines them, and report unsupported keys as
   losses (DESIGN §4.8 “Formats with a fixed external meaning”).
7. **Keep EDF/EHF fixed in code unless the editor needs line-level text
   files.** If M5 adds a text-file editor, expose the existing `EdfEncoding`
   and EHF tag model as document metadata; do not try to force them into
   record layout items.
8. **Document `byte` and EGF boundary.** `byte` exists in the layout language
   but is unused by the 2013 pubs/maps; keep it for raw/reserved bytes and
   future formats. EGF is intentionally fixed code (PE/DIB needs non-EO
   little-endian integers, fixed offsets, tagged bit fields and alignment that
   the layout language does not model; DESIGN §4.8).

### 5.2 For M7 (map schema: layers, entity tables, EMF layout)

1. **Add a single-document map layout mode.** EMF is one map object, not a
   sequence of records: `header.magic = "EMF"` followed by fixed header
   fields (including the 24-byte encoded name), then counted sections, nine
   fixed layers and signs, with no file-level record count and trailing-byte
   rejection (`emf.rs:236-411`, `418-555`). Use a layout kind `file = "single"`
   (or `records = "single"`) where the top-level items describe one document
   and `checksum` header items carry `rid[0]`/`rid[1]` or are bound to map
   header fields (`rid` is two shorts, `Mapcontrol.cpp:881-882`). Do not
   pretend each map is a repeated 46-byte record; otherwise the decoder
   would loop or read a bogus second header.
2. **Map header fields are schema fields, not hidden code.** Expose
   `rid[0]`, `rid[1]`, `name` (encoded string), `map_type`, `timed_effect`,
   `music_id`, `music_control`, `ambient_sound_id`, `width`, `height`,
   `fill_tile`, `map_available`, `can_scroll`, `relog_x`, `relog_y`,
   `reserved_header_byte` with their enum/bool/range semantics
   (`model.rs`-style types; `map/protocol.xml:162-180`; `emf.rs:105-129`).
   Keep width/height stored as one-less-than-world-size and document the
   server/client +1/inclusive rule (`Mapcontrol.cpp:879-880`;
   `Mapprotection.cpp:168-169`).
3. **Graphic layers.** Describe the nine vanilla layers as a fixed 9-element
   `graphic_layers` list in schema order (`ground, objects, overlay, down_wall,
   right_wall, roof, top, shadow, overlay2`; `map/protocol.xml:185-196`;
   `map.rs:16-31`) with each layer’s rows and tiles as row-sparse lists. Each
   layer definition also carries the editor/renderer metadata from M4.9
   decision 3: gfx library, draw order, pixel offsets/anchoring, animation
   (frame count/rate rules), and the client draw pass it joins
   (`M4.9.md:59-71`; `DESIGN.md` D37). The layout uses the row-sparse encoding
   (`rows_count C`, row `y C`, `tiles_count C`, tile `x C`, `graphic S`),
   which can be written as nested arrays with element-local length items or
   a `row_sparse` shorthand (recommended for readability and validators).
4. **Entity tables and extensible extra fields.** Model `npcs` (id S,
   spawn_type C, spawn_time S, amount C), `legacy_door_keys` (key S), `items`
   (key S, chest_slot C, item_id S, spawn_time S, amount T),
   `tile_spec_rows` (tile_spec C/enum), `warp_rows` (destination_map S,
   destination_x/y C, level_required C, door S), and `signs` (x/y C,
   `string_data` encoded short-prefixed with length +1, `title_length` C) as
   entity layers with fields, refs, editor hints and `applies`/`cases` like
   record schemas (`M4.9.md:62-71`; `map/protocol.xml:76-142`;
   `emf.rs:273-390`). Extra metadata fields added in the map schema need a
   defined storage policy: if a field has no on-disk encoding it is
   project-only, and an extra field mapped into a reserved/unknown EMF region
   needs a layout item and validation; do not silently drop it on export.
5. **EMF encoded string support is mandatory for both map name and sign
   text.** Map name is fixed 24 bytes padded with 0xFF and cut at the first
   0xFF (`map/protocol.xml:166`; `Mapprotection.cpp:161-182`; `emf.rs:426-443`,
   `909-915`); sign text is short-prefixed with an offset of +1 and a trailing
   `title_length` char, with the client reading the trailing byte as the
   leading title-length byte due to the deobfuscation order
   (`Mapprotection.cpp:435-450`; `Sys_mouse.cpp:3255-3273`; `emf.rs:365-389`,
   `523-551`). Preserve raw sign fallback when the split is not lossless
   (`map.rs:146-168`; `emf.rs:685-717`).
6. **Validation from the schema.** Map validation should derive coordinate
   bounds (0..=stored width/height, chars), tile-spec enum 0..36, map/music/
   effect enums and item/NPC/map refs from the map schema, not from names or
   constants in the editor. Note that `map_type` only has Normal=0/Pk=3, and
   keep reserved/unknown values rather than rejecting them on import
   (`map/protocol.xml:3-6`; `emf.rs:255-271`).
7. **Non-numeric map variants remain passthrough** for v1 (D36;
   `vanilla.rs:250-261`; `M0-survey.md:122-123`); add them to the map schema
   only when their layouts are surveyed separately.

### 5.3 Decisions (user, 2026-12-16)

- **Ranges:** presets declare the game's real min/max for a field wherever the game defines
  one, clamped to what the encoding can hold (`min(game max, encoding max)`). Where the game
  defines no narrower range, the bounds are the encoding's capacity. Validation enforces
  them. (Applied to the presets by M4.9 task J.)
- **Schema changes change the files.** The project schema is the file format: adding a field
  to a schema (for example a new field on NPC spawns) also adds it to that schema's layout, so
  exports write it at the position the schema defines, in the EMF as in the pubs. Extra
  fields are not dropped or stored in sidecars. Only formats whose meaning is fixed outside
  the project (EOSERV INI keys, SQL) can still report a loss for a field they have no place for.

### 5.4 Open questions

- Should the map schema use the existing nested-array layout (with local
  length items) or add an explicit `row_sparse` encoding? Both can round-trip
  EMF; a shorthand improves schema readability and error messages but adds a
  new layout AST node. M7 should pick one and make the schema editor render
  it cleanly.
- Should EOSERV INI import/export beyond `formulas.ini` be added in M5/M7, or
  remain a later import/export task? DESIGN lists EOSERV INI files as an
  import/export target, but today only `eoserv_formulas.rs` converts
  `formulas.ini`; the other data tables are surveyed here as source mappings
  (`../etheos/src/world.cpp:397-403`; `docs/schema.md` and `M4.9.md:80-84`).
- Should `bool` fields ever preserve arbitrary stored values (as ENF
  `boss`/`child` do today via `int`), or is non-zero→1 normalization
  acceptable for new bool encodings? EMF booleans only need non-zero truthiness,
  while ENF must preserve values above 1 for byte-exact round trips (M0
  survey `M0-survey.md:363-365`).
- Is a schema description of EGF ever desirable? The current writer
  canonicalises PE/DIB bytes (bitmap-identical, not byte-identical,
  `docs/egf.md:110-131`), so a schema would describe a clean reconstruction
  rather than arbitrary source files; DESIGN §4.8 currently keeps EGF fixed
  in code.
