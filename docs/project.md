# The project format

A project is a plain-text folder (DESIGN.md §4, D12). It is meant to be
committed to git and diffed one record at a time. `eostudio-cli new <dir>`
creates the skeleton; `eostudio-cli import vanilla` fills it from a Vanilla
server folder and `eostudio-cli import client` fills it from a 0.0.28 client
folder.

## Layout

```text
eostudio.toml              manifest (this document)
formulas.toml              project formulas and class stat groups (M4.5 F6)
schema/<table>.toml        record schemas copied from a preset
ids.lock.toml              key -> numeric id lock, per table
items/<key>.toml           records, one file per key
npcs/<key>.toml            records; drops and talk are attached sections
spells/<key>.toml
classes/<key>.toml
shops/<key>.toml
skill_masters/<key>.toml
inns/<key>.toml
maps/<key>.toml            project maps (DESIGN.md §4.5)
quests/<key>.oqf           original 0.0.28 quest sources (verbatim text)
quests/<key>.eqf           EO+ quest sources (verbatim text)
gfx/gfxNNN/<id>.png        one PNG per EGF RT_BITMAP resource id
gfx/gfxNNN/_meta.toml      the file's most common BitmapFormat as `default` and
                           per-id `overrides` where a bitmap's format differs
client/strings/datNNN.toml EDF string tables (encoding, lines, trailing_newline)
client/help/<name>.txt     EHF help pages as UTF-8 text with LF, tags kept as written
client/help/_meta.toml     per-page encoding / line ending / trailing newline details
passthrough/server/<path>  server files kept verbatim under their original path
passthrough/client/<path>  client files kept verbatim under their original path
.gitignore
.gitattributes             ids.lock.toml merge=eostudio-ids
```

`formulas.toml` holds the project's named combat/progression formulas, class
stat groups and `max_level = 253` level cap (`docs/combat.md`); older files
without `max_level` load the 253 default and are rewritten on save. When
missing from an older project it is created with the original-server defaults
on the next save. It is canonical TOML with a stable formula order.

`new` also runs `git init` and sets the local `merge.eostudio-ids.name` /
`merge.eostudio-ids.driver` config entries when `git` is on `PATH`; otherwise
it prints a warning and skips the git steps. It refuses a non-empty directory.

`passthrough/` is scoped by side: server import stores files under
`passthrough/server/<path>` (for example `passthrough/server/pub/dbb001.ebf`
and `passthrough/server/maps/00005christmas.emf`) and client import stores
unmodelled client files under `passthrough/client/<path>` (audio, executables,
`maps/00001.emf`, and so on). Exporting each side copies only its own scope
back to the original relative path.

## `eostudio.toml`

```toml
format_version = 2
name = "Harbor World"
preset = "0.0.28"
target_game_version = "0.0.28"

[targets]

[files."pub/dat001.eif"]
checksums = [1234, 5678]
version = 1
content_hash = "0d4a2f4c9a1b7e55"
order = ["iron_sword", "wooden_sword"]
```

- `format_version` is `2`. A future incompatible format bumps it. Version 1
  projects load and migrate once: skill-master skill rows had their
  `int_requirement` and `wis_requirement` values swapped to the canonical
  model (INT means INT, WIS means WIS), the unmodified/legacy `skill_masters`
  schema layout is upgraded to the current preset, and the manifest is saved
  as version 2. Loading again is idempotent and does not swap values twice.
- `name` is the project display name (`--name` on `new`, otherwise the
  directory name).
- `preset` is the built-in schema preset the project's `schema/` was copied
  from (`0.3.x` or `0.0.28`). From then on `schema/` is authoritative.
- `target_game_version` is `"0.3.x"` or `"0.0.28"` (DESIGN D2).
- `[targets]` holds the project's named build/export targets, one
  `[targets.<name>]` table each (`name` is a lowercase key):
  ```toml
  [targets.local]
  format = "vanilla"              # vanilla | eoserv | deep | client
  target_game_version = "0.0.28"  # 0.3.x | 0.0.28
  output = "build/local"          # relative to the project or absolute
  id_policy = "stable"            # stable | compact
  server_schema = "eo-verity"     # optional: eo-verity | eoserv | reoserv
  engines = ["sqlite", "mysql"]   # optional migration engines (default both)
  ```
  `build <project> <target>` builds one target, `build <project> --all` builds
  every target in name order through `eostudio-formats::build::run`.
  Validation errors block a build unless `--allow-errors` is given. A compact
  build (or `BuildOptions::renumber`) renumbers locked ids densely in key order
  and writes `migrations/id-mapping.json` plus guarded, transactional SQL
  scripts under the output's `migrations/` folder for each configured server
  schema and engine. `eostudio-cli migrate-db <db> <mapping.json>` is the
  SQLite Rust fallback for packed player fields; MySQL scripts rewrite packed
  strings with SQL directly and have no separate fallback tool.
- `[files."<source path>"]` records one exported binary pub file (including
  each split part such as `pub/dat002.eif`):
  - `checksums`: the carried header checksum/signature values in layout order
    (`[]` for magic-only server pubs).
  - `version`: the carried header version byte, when the layout has one.
  - `content_hash`: a 64-bit FNV-1a hash over the file's record bodies in file
    order, with length framing per record, as 16 lowercase hex digits. The
    header count and checksums are not part of the hash.
  - `order`: optional record key order, written only when it differs from
    ascending locked-id order (see below).
  - `eof`: for split pub files whose source ended with the export artifact
    record named `eof`, the dropped record's raw field values as a nested
    `[files."<source path>".eof]` table. `eof` is never a project record, key
    or lock entry; export writes it back byte-identically. A source file
    without a trailing `eof` (the 0.0.28 class pub) has no `eof` table.

On export, a file whose current content hash equals `content_hash` reuses the
stored checksums and version, giving byte identity. If the content changed, a
new checksum is derived deterministically from the new content hash and the
header item index; the version byte is carried. Exporting the same project
twice therefore produces identical bytes, and no random signatures are ever
generated. A newly created part derives its checksums the same way and takes
its version from another manifest entry for the same table when one exists.

Map `rid` signatures live in `maps/<key>.toml` (the map header itself). Quests
are plain text and have no header. Passthrough files are copied verbatim.

Projects created before M4.5 may still contain a trailing `eof` record in
`items/`, `npcs/`, `spells/` or `classes/` and its lock entry. Loading such a
project drops the record and lock entry, stores its fields in the pub manifest
metadata, marks the cleanup files dirty and logs a one-time Output note; saving
completes the migration.

## Graphics library names

A project may name its graphics libraries in `eostudio.toml`:

```toml
[gfx.names]
1 = "Menu Interface"
15 = "Male Hats"
```

The keys are client `GfxLibrary` numbers (`gfx001` is `1`, matching
`eo-verity/client/game-0.3.29k/Fileprotection.h:21-53`). Names default to the
client enum's names ("Menu Interface", "Male Hair", "NPCs", "Visual
Documents", ...); only overrides that differ from the default are written, in
ascending numeric order, so an unchanged manifest stays canonical. Renaming a
library in the project tree updates `[gfx.names]` and marks the manifest
dirty; the rename is undoable and is used in the tree, document tabs, graphics
pickers and the status/Output messages.

## Graphics

`gfx/<file>/<id>.png` holds one deterministic RGBA8 PNG per EGF `RT_BITMAP`
resource, and `gfx/<file>/_meta.toml` records only the DIB format:

```toml
[default]
bit_depth = 16
compression = 3
masks = { blue = 31, green = 2016, red = 63488 }

[overrides.1]
bit_depth = 24
compression = 0
masks = false
```

`BitmapFormat` holds only the fields that affect decoded pixels or the bitmap
type: `bit_depth`, `compression` and `masks` (BI_BITFIELDS). An override lists
only the fields that differ from `default`; `masks = false` clears an inherited
mask set. Legacy DIB header metadata, DPI fields, raw `biSizeImage`/`biClr*`,
V4/V5 tails, true-colour palettes, row order and junk side bytes are normalised
on import and written canonically on encode (see `docs/egf.md` "Normalised on
import"). `_meta.toml` therefore carries overrides only where these remaining
format fields genuinely differ.

Junk side data from the original DIB (non-zero row padding, the unused 16-bpp
high bit, trailing bytes) is dropped on import (M2.1 decision): PNGs keep the
decoded pixels and the format keeps only bit depth, compression and masks.
Project load lists `gfx/<file>/` and reads `_meta.toml` only; PNG bytes
are read and decoded lazily through the `Fs` trait. Saving rewrites only
added/changed/removed PNGs and the `_meta.toml`, and EGF export rebuilds clean
minimal PE files via `write_egf`.

## Client text data

- EDF string tables are stored as `client/strings/datNNN.toml` with an
  `encoding` name (`plain`, `line_scramble_7`, `whole_file_scramble_26`), the
  array of decoded `lines` and `trailing_newline`.
- EHF pages are stored as `client/help/<name>.txt`, UTF-8 with LF line endings
  and tags kept verbatim. `client/help/_meta.toml` records each page's source
  encoding, line ending, trailing newline and any odd (untagged/multi-tag) line
  numbers so export is byte-exact.
- `config/setup.ini` is per-user client configuration and is not tracked; client
  import skips it and reports it with that reason. Other files under `config/`
  are stored under `passthrough/client/`.

`new --lfs` adds `gfx/**/*.png filter=lfs diff=lfs merge=lfs -text` to
`.gitattributes` (on top of the id-lock merge driver line).

## Own-id fields

Shops, skill masters and inns are identified by their behaviour id field, not
by position (`eo-verity/server/src/game/{Shopvalues,Learnvalues,Innvalues}.cpp`).
Their schemas mark `behavior_id` with the `id` role:

- a table has at most one `id` field;
- it must be an `int`;
- an attached table may not have one.

An `id` field is **not written to record TOML**. On import the importer seeds
`ids.lock.toml` from the value in the binary record; on export the locked id
fills the field. Record files therefore stay stable when ids change only in
the lock.

Positional tables (`items`, `npcs`, `spells`, `classes`) use 1-based record
position as their id. Maps use the number in `maps/NNNNN.emf`; quests use the
number in `quests/NNNNN.txt`. Attached `drops` and `talk` records are keyed by
their owning NPC id, which is the NPC's locked id.

## Record order

Byte-identical export needs the original record order:

- Positional tables are always written in ascending id order, with blank
  placeholder records built from schema defaults for gaps. Split pub tables
  are re-split at 900 records per part (250 for classes).
- Own-id tables (shops, skill masters, inns) and attached files (drops, talk)
  are written in ascending locked id order unless the manifest file entry has
  an `order` list. The importer writes `order` only when the source file's
  record order differs from ascending id order. For attached files the list
  holds the owning record's key for each record (repeated when one owner has
  several records).
- New rows not covered by `order` follow in ascending locked-id/key order.

The 0.0.28 test data happens to be sorted by id for every table and attached
file, so its manifest entries have no `order` lists.

## Save behaviour

The project tracks dirtiness per schema file, record, map, quest, client
text file, graphics PNG / `_meta.toml` and passthrough file:

- Saving writes only dirty items, and compares the canonical bytes with the
  existing file first, so an unchanged file is never rewritten.
- Removed records, maps, quests and passthrough files are deleted.
- Attached records are stored inside the owning record's TOML; editing an
  attached section marks the owner dirty.
- On native targets `Project::load` reads and parses files in parallel with
  `std::thread::scope`; on wasm it runs sequentially. The core crate remains
  wasm-clean and accesses files only through the `Fs` trait (`NativeFs` on
  native, `MemoryFs` for tests).
