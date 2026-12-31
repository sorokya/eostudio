# The project format

A project is a plain-text folder ([DESIGN.md](../DESIGN.md) §4). It is meant to be
committed to git and diffed one record at a time. `eostudio-cli new <dir>`
creates the skeleton; `eostudio-cli import vanilla` fills it from a Vanilla
server folder and `eostudio-cli import client` fills it from a 0.0.28 client
folder.

## Layout

```text
eostudio.toml              manifest (this document)
formulas.toml              project formulas and class stat groups
schema/<table>.toml        record schemas copied from a preset
schema/strings.toml        client string tables: EDF layouts, groups and languages
ids.lock.toml              key -> numeric id lock, per table
items/<key>.toml           records, one file per key
npcs/<key>.toml            records; drops and talk are attached sections
spells/<key>.toml
classes/<key>.toml
shops/<key>.toml
skill_masters/<key>.toml
inns/<key>.toml
maps/<key>.toml            project maps
quests/<key>.oqf           original 0.0.28 quest sources (verbatim text)
quests/<key>.eqf           EO+ quest sources (verbatim text)
gfx/gfxNNN/<id>.png        one PNG per EGF RT_BITMAP resource id
gfx/gfxNNN/_meta.toml      the file's most common BitmapFormat as `default` and
                           per-id `overrides` where a bitmap's format differs
gfx/client_tables.toml     editable client drawing values (offsets, tables, fixed places)
client/strings/datNNN.toml EDF string tables (encoding, lines, trailing_newline)
client/help/<name>.txt     EHF help pages as UTF-8 text with LF, tags kept as written
client/help/_meta.toml     per-page encoding / line ending / trailing newline details
.gitignore
.gitattributes             LF line endings for canonical text and verbatim quests,
                           ids.lock.toml merge=eostudio-ids and Git LFS for
                           gfx/**/*.png
```

`formulas.toml` holds the project's named combat/progression formulas, class
stat groups and `max_level = 253` level cap (`docs/combat.md`). It is required
and canonical TOML with a stable formula order.

`new` also runs `git init` and sets the local `merge.eostudio-ids.name` /
`merge.eostudio-ids.driver` config entries when `git` is on `PATH`; otherwise
it prints a warning and skips the git steps. It refuses a non-empty directory.
Every new project enables Git LFS for `gfx/**/*.png` in `.gitattributes`. If
`git-lfs` is not installed, project creation still succeeds and prints a plain
warning (in the New Project status/log in the app, and on stderr from the CLI).

Imports store only files EO Studio parses; there is no `passthrough/` folder in a new project.
An old project may still have one: those files open as before, are never deleted or loaded, are
not written by build or export, and one warning in Problems asks you to remove them.

## `eostudio.toml`

```toml
format_version = 2
name = "Harbor World"
preset = "0.0.28"

[targets]

[targets.client]
format = "client"
output = "build/client"
id_policy = "stable"

[targets.deep]
format = "deep"
output = "build/deep"
id_policy = "stable"
server_schema = "reoserv"
engines = ["sqlite", "mysql"]

[targets.eoserv]
format = "eoserv"
output = "build/eoserv"
id_policy = "stable"
server_schema = "eoserv"
engines = ["sqlite", "mysql"]

[targets.vanilla]
format = "vanilla"
output = "build/vanilla"
id_policy = "stable"
server_schema = "eo-verity"
engines = ["sqlite", "mysql"]

[files."pub/dat001.eif"]
checksums = [1234, 5678]
version = 1
content_hash = "0d4a2f4c9a1b7e55"
order = ["iron_sword", "wooden_sword"]
```

- `format_version` is `2`. A project with any other version is rejected.
- `name` is the project display name (`--name` on `new`, otherwise the
  directory name).
- `preset` is the built-in schema preset the project's `schema/` was copied
  from (`0.3.x` or `0.0.28`). From then on `schema/` is authoritative. The
  preset also determines the export game version; there is no
  separate `target_game_version` field.
- `imported_files` is an optional sorted list of target files whose source file
  was imported even though the target writes it fresh (for example
  `"arenas.ini"` or `"config/Arenas.ron"`). Such a file stays in the build even
  when empty or after the last arena is removed. Without arenas and without
  this entry the arena files (`arenas.ini`, `config/Arenas.ron` and
  `pub/dta001.eaf`) are not written, so a project built into an existing server
  folder never replaces its arena file with an empty one.
- `[targets]` holds the project's build/export targets, one
  `[targets.<name>]` table each (`name` is a lowercase key):
  ```toml
  [targets.deep]
  format = "deep"                 # vanilla | eoserv | deep | client
  output = "build/deep"           # relative to the project or absolute
  id_policy = "stable"            # stable | compact
  server_schema = "reoserv"       # optional: eo-verity | eoserv | reoserv
  engines = ["sqlite", "mysql"]   # optional migration engines (default both)
  ```
  Every newly created project (New Project, CLI `new`, and imports that create
  a project) starts with five targets: `client` (Client, `build/client`),
  `vanilla` (Vanilla Server, `build/vanilla`), `eoserv` (EOSERV Server,
  `build/eoserv`), `deep` (Deep Server, `build/deep`) and `reoserv` (REOSERV,
  `build/reoserv`). Projects made with 0.1.0 have the first four. Their formats are
  fixed; Manage Targets edits their output folder, id policy and SQL migration
  options, and Restore Defaults brings back any removed default target. The
  game version is always the project's schema preset.
  `build <project> <target>` builds one target, `build <project> --all` builds
  every target in order through `eostudio-formats::build::run`.
  Output folders inside the project are built without asking. A target whose
  output folder is outside the project asks the first time per project and
  folder in the app; choosing a changed folder in Build Targets counts as
  consent for that target only, while untouched outside targets still ask on
  their first build. The warning is stronger for the home folder, a drive
  root, a system folder, hidden folders below home, `~/Library` on macOS,
  `AppData` on Windows and startup folders; those that hold another
  program's settings say so. The command line `build` stops with exit code 1
  and names the folder and `--allow-outside`; `export <project> <out>` takes
  its folder as consent. An output folder that is or contains `.git` in any
  spelling or link, the project folder itself, a parent of the project, or
  one of the project's own data folders or files (`schema`, every schema
  table folder, `maps`, `quests`, `gfx`, `client`, `gui`,
  `.eostudio`, `eostudio.toml`, `ids.lock.toml`, `formulas.toml`,
  `music.toml`) is refused always, including with `--allow-outside` and for
  export; the message suggests another folder such as `build/vanilla`. Build
  and export files are written only through checked relative paths below the
  output folder: absolute paths, `.` and `..`, empty parts, Windows device
  names, control characters and `.git` in any spelling are refused before
  anything is written, and links in the output folder that lead outside it
  are not followed. The output folder itself may be a link the user chose.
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
    Schema edits migrate the stored `eof` fields like every other record and
    keep unknown entries. When a project made by an older version has a stored
    `eof` that no longer fits its schema (a missing field, for example), export
    uses the field default and reports a value that no longer fits in the loss
    report instead of stopping the build.

On export, a file whose current content hash equals `content_hash` reuses the
stored checksums and version, giving byte identity. If the content changed, a
new checksum is derived deterministically from the new content hash and the
header item index; the version byte is carried. Exporting the same project
twice therefore produces identical bytes, and no random signatures are ever
generated. A newly created part derives its checksums the same way and takes
its version from another manifest entry for the same table when one exists.

Map `rid` signatures live in `maps/<key>.toml` (the map header itself). Quests
are plain text and have no header. Passthrough files are copied verbatim.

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
high bit, trailing bytes) is dropped on import: PNGs keep the
decoded pixels and the format keeps only bit depth, compression and masks.
Project load lists `gfx/<file>/` and reads `_meta.toml` only; PNG bytes
are read and decoded lazily through the `Fs` trait. Saving rewrites only
added/changed/removed PNGs and the `_meta.toml`, and EGF export rebuilds clean
minimal PE files via `write_egf`.

## Client Drawing export

`gfx/client_tables.toml` is the canonical editable copy of the client's
hard-coded drawing values. For client builds, the same values can be exported
from **Project > Export > Client Drawing…** (also the Export Client Drawing
button in the Client Drawing document) or with:

```sh
eostudio-cli export client-drawing <project_dir> <out_dir> \
  [--format json|ini|toml|c|rust|all] [--changed-only] \
  [--categories npcs,effects,weapons,hats_shields,skins,poses,labels,gold]
```

The export file is named `client_drawing.<ext>` with one format per run:

- **JSON** (`client_drawing.json`) – metadata plus one array per group; each
  row has `key`, optional `id`, its tags and every field.
- **INI** (`client_drawing.ini`) – metadata at the top, then one
  `[<group>.<key>]` section per value.
- **TOML** (`client_drawing.toml`) – metadata then one `[[<group>]]` table per
  value, suitable for tools that read the project format.
- **C Header** (`client_drawing.h`) – C89-compatible `static const` structs
  and arrays (`EO_NPC_DRAWING`, `EO_EFFECT_DRAWING`, `EO_WEAPON_DRAWING`, …)
  with a separate `EO_EFFECT_FRAME_DRAWING` array for per-frame effect offsets;
  compiles as C89 and C++. Booleans are `int` fields documented with
  `/* bool */`.
- **Rust Module** (`client_drawing.rs`) – matching `pub struct` types and
  `pub const` slices (`NPC_DRAWING`, `EFFECT_DRAWING`, `EFFECT_FRAME_DRAWING`,
  …) for direct inclusion in a Rust client.

All five formats are rendered from one walk over every value, so no format can
omit a field. Output is deterministic: no timestamps or machine-specific text
are written, and exporting the same project twice produces identical bytes.
The selected groups are filtered before export. **Only values changed from the
client default** exports just the values that differ from the project preset's
defaults (JSON/INI/TOML omit unchanged fields, and the readers start from the
preset defaults and merge the file back together; C/Rust list only changed
rows). The JSON, INI and TOML readers live in
`eostudio_formats::client_drawing` (`read_json`, `read_ini`, `read_toml`,
`read_client_drawing`) and round-trip full and changed-only exports exactly.
The app remembers the chosen format, groups, changed-only option and output
folder per project in the user settings file (not in the project).

## Client text data

- EDF string tables are driven by `schema/strings.toml` and stored as
  `client/strings/datNNN.toml` with an `encoding` name (`plain`,
  `line_scramble_7`, `whole_file_scramble_26`), the array of decoded `lines`
  and `trailing_newline`. `dat002.edf` (the credits check) is derived from
  `dat001` at export and is not stored as an editable table. `dat003` is
  edited as a word list and written as one `:`-terminated line. Files
  `dat005`/`dat007`/`dat009`/`dat011` (dialog) and
  `dat006`/`dat008`/`dat010`/`dat012` (UI) are presented as two multilingual
  documents with one column per schema-defined language.
- EHF pages are stored as `client/help/<name>.txt`, UTF-8 with LF line endings
  and tags kept verbatim. `client/help/_meta.toml` records each page's source
  encoding, line ending, trailing newline and any odd (untagged/multi-tag) line
  numbers so export is byte-exact.
- `config/setup.ini` is per-user client configuration and is not tracked; client
  import skips it and reports it with that reason. Other files under `config/`
  are not imported.

New projects write a `.gitattributes` that keeps canonical project text as LF
on every platform (`* text=auto eol=lf`, so Git for Windows with
`core.autocrlf=true` does not check files out as CRLF), keeps quest sources
(`quests/*.oqf`, `quests/*.eqf`) byte for byte, routes `ids.lock.toml` through
the id-lock merge driver, and adds Git LFS for
`gfx/**/*.png filter=lfs diff=lfs merge=lfs -text`. `passthrough/**` is no
longer listed. Existing projects are not modified on open; only new projects
get the file.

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


## Client drawing values

`gfx/client_tables.toml` stores the drawing values the original Endless Online
client compiles into its code: NPC frame and attack offsets, idle and
see-through flags; spell-effect layers, frame/loop counts, per-frame positions
on characters and NPCs, and the player-only flicker; weapon swing rows, ranged
and instrument flags; hat hair modes; shield back-wearing; extra body-part
skins; character pose layer offsets and screen positions; fixed places for name
tags, speech balloons, health bars, damage numbers and swing effects; drawing
constants; and the gold pile pictures by amount.

The file is canonical TOML with a header comment, `version = 1`, `preset`
(`0.3.x` or `0.0.28`), and one inline-table line per graphic or row in stable
group and field order. Every value is written out, so another program can read
it without knowing the built-in defaults. Units are pixels: x grows to the
right and y grows downward as the player sees them; directions are
`down=0, left=1, up=2, right=3`; graphic ids count from 1 (character skin
values count from 0).

- A new project and every import write the preset's defaults; `0.3.x` matches
  the 0.3.29K client and `0.0.28` keeps the 0.0.28 values where they differ
  (NPC graphic 11's frame offset, the NPC anchor and NPC health/damage places,
  floor-sit and ranged back-shield offsets, and no kind-skin layers).
- A project without the file loads the defaults of its manifest preset and is
  not marked dirty; the file is written at the next save that has any change.
- A malformed file is listed under Problems with the place of the error; the
  project opens with the preset defaults and the malformed file is never
  overwritten, deleted or renamed until the user fixes or removes it.
- Editing the values is an ordinary project edit: undo/redo, dirty state,
  crash recovery, external reload, Git diff and export all treat
  `gfx/client_tables.toml` like the other canonical project files.

The same values can be exported from the app or the CLI as JSON, INI, TOML, a
C header or a Rust module (see `docs/project.md` Export section below).

## Save behaviour

The project tracks dirtiness per schema file, record, map, quest, client
text file, graphics PNG / `_meta.toml`, `gfx/client_tables.toml` and
`formulas.toml`:

- Saving writes only dirty items, and compares the canonical bytes with the
  existing file first, so an unchanged file is never rewritten.
- Removed records, maps and quests are deleted. Old files under `passthrough/` are never touched.
- Attached records are stored inside the owning record's TOML; editing an
  attached section marks the owner dirty.
- On native targets `Project::load` reads and parses files in parallel with
  `std::thread::scope`; on wasm it runs sequentially. The core crate remains
  wasm-clean and accesses files only through the `Fs` trait (`NativeFs` on
  native, `MemoryFs` for tests).
